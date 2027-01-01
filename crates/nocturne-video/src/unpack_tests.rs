//! What the test camera cuts into packets, put together again.

use bytes::Bytes;

use super::*;
use crate::bits;
use crate::camera::pack::Packer;
use crate::camera::{self, strict};
use crate::rtp::{Sequence, Step};
use crate::sdp::Announcement;
use crate::testkit::{fnv, hex, moment, small};

/// Packets in, frames out, with the numbers of the packets followed as a
/// session follows them.
struct Reader {
    unpacker: Unpacker,
    sequence: Sequence,
    frames: Vec<Frame>,
}

impl Reader {
    fn new(description: &str) -> Self {
        let announced = Announcement::read(description.as_bytes()).unwrap();
        let section = &announced.sections[0];
        Self {
            unpacker: Unpacker::new(section, &section.formats[0]).unwrap(),
            sequence: Sequence::default(),
            frames: Vec::new(),
        }
    }

    fn take(&mut self, packets: &[Vec<u8>]) {
        for bytes in packets {
            let packet = Packet::read(bytes).unwrap();
            let missing = match self.sequence.step(packet.sequence) {
                Step::Follows => None,
                Step::Missing(packets) => Some(packets),
                Step::Again | Step::Anew => panic!("the camera counts wrong"),
            };
            self.unpacker
                .packet(&packet, missing, &mut self.frames)
                .unwrap();
        }
    }
}

const H264: &str = "m=video 0 RTP/AVP 96\na=rtpmap:96 H264/90000\n";
const H265: &str = "m=video 0 RTP/AVP 98\na=rtpmap:98 H265/90000\n";
const JPEG: &str = "m=video 0 RTP/AVP 26\n";

/// Cuts a body into its units again.
fn units(mut body: &[u8]) -> Vec<Vec<u8>> {
    let mut units = Vec::new();
    while let Some((length, rest)) = body.split_first_chunk::<4>() {
        let (unit, rest) = rest.split_at(u32::from_be_bytes(*length) as usize);
        units.push(unit.to_vec());
        body = rest;
    }
    assert!(body.is_empty());
    units
}

/// The camera's film: number `n` as units, a whole picture every 25.
fn film_h264() -> impl FnMut(u32) -> Vec<Bytes> {
    let mut writer = camera::h264::Writer::new(small(), 25);
    move |number| match number % 25 {
        0 => writer.key(&moment(number)),
        _ => writer.next(&moment(number)),
    }
}

fn film_h265() -> impl FnMut(u32) -> Vec<Bytes> {
    let mut writer = camera::h265::Writer::new(small(), 25);
    move |number| match number % 25 {
        0 => writer.key(&moment(number)),
        _ => writer.next(&moment(number)),
    }
}

/// A stranger sends the beginning of a unit, and then pieces of it for ever.
#[test]
fn a_unit_whose_end_never_comes_is_not_kept() {
    for (description, kind, head) in [
        (H264, 96, &[0x7c, 0x05][..]),
        (H265, 98, &[0x62, 0x01, 0x13][..]),
    ] {
        let mut reader = Reader::new(description);
        let mut most = 0;
        for number in 0..200 {
            let mut payload = head.to_vec();
            if number == 0 {
                *payload.last_mut().unwrap() |= 0x80;
            }
            payload.resize(60_000, 0x55);
            reader.take(&[crate::testkit::packet(kind, number, 3600, &payload)]);
            let Unpacker::Units(units) = &reader.unpacker else {
                panic!("{description}");
            };
            let held = units.fragment.as_ref().map_or(0, BytesMut::len);
            assert!(held <= MAX_UNIT, "{held} bytes of {description}");
            most = most.max(held);
        }
        reader.unpacker.end(&mut reader.frames).unwrap();
        assert!(most > MAX_UNIT / 2 && reader.frames.is_empty());
        assert_eq!(reader.unpacker.dropped(), 1);
    }
}

#[test]
fn units_cut_into_packets_come_back_whole_and_in_order() {
    let mut film = film_h264();
    let mut packer = Packer::new(96, 7, 65_530);
    let mut reader = Reader::new(H264);
    let mut shown = strict::H264::default();
    for number in 0..30 {
        let sent = film(number);
        let packets = packer.h264(&sent, number * 3600);
        reader.take(&packets);
        let frame = reader.frames.pop().expect("a picture at its marker");
        assert!(reader.frames.is_empty());
        assert_eq!(frame.ticks, number * 3600);
        assert_eq!(frame.gap_before, None);
        assert_eq!(frame.kind == Kind::Key, number % 25 == 0);
        assert_eq!(frame.description.is_some(), number == 0);
        if let Some(description) = &frame.description {
            // What the sets say goes to the strict reader from the record: the
            // sets of H.264 stand behind six and three bytes of it.
            let record = &description.own_record;
            let sps = usize::from(record[7]);
            shown.unit(&record[8..8 + sps]);
            shown.unit(&record[8 + sps + 3..]);
            assert_eq!(description.name, "avc1.42E01E");
            assert_eq!((description.width, description.height), (320, 192));
        }
        let units = units(&frame.body);
        // The sets are not in the picture; everything else is, as it was.
        assert_eq!(units, [sent.last().unwrap().to_vec()]);
        let picture = shown.unit(&units[0]).unwrap();
        assert_eq!(picture.key, number % 25 == 0);
    }

    let mut film = film_h265();
    let mut packer = Packer::new(98, 7, 0);
    let mut reader = Reader::new(H265);
    for number in 0..30 {
        let sent = film(number);
        let packets = packer.h265(&sent, number * 3600);
        reader.take(&packets);
        let frame = reader.frames.pop().expect("a picture at its marker");
        assert_eq!(units(&frame.body), [sent.last().unwrap().to_vec()]);
        assert_eq!(frame.kind == Kind::Key, number % 25 == 0);
        if let Some(description) = &frame.description {
            assert_eq!(description.codec, crate::Codec::H265);
            assert!(description.name.starts_with("hvc1.1."));
            assert_eq!((description.width, description.height), (320, 192));
        }
    }

    let mut packer = Packer::new(26, 7, 0);
    let mut reader = Reader::new(JPEG);
    for number in 0..3 {
        let scan = camera::jpeg::scan(&small(), &moment(number));
        reader.take(&packer.jpeg((320, 192), &scan, number * 3600));
        let frame = reader.frames.pop().expect("a picture at its marker");
        assert_eq!(frame.kind, Kind::Key);
        let scan_at = frame.body.len() - 2 - scan.len();
        assert_eq!(frame.body[scan_at..][..scan.len()], scan);
        assert_eq!(jpeg::size(&frame.body), Some((320, 192)));
    }
}

#[test]
fn a_lost_packet_waits_for_the_next_whole_picture_and_is_counted() {
    // Lost: the middle of a whole picture, its last packet, a small picture
    // altogether, and the first packet of one.
    type Lose = fn(&mut Vec<Vec<u8>>);
    let ways: [(u32, u64, Lose); 4] = [
        (25, 25, |packets| drop(packets.remove(3))),
        (25, 25, |packets| drop(packets.pop())),
        (30, 19, |packets| packets.clear()),
        (30, 20, |packets| drop(packets.remove(0))),
    ];
    for (at, dropped, lose) in ways {
        let mut film = film_h264();
        let mut packer = Packer::new(96, 7, 1);
        let mut reader = Reader::new(H264);
        let mut lost = 0;
        for number in 0..60 {
            let mut packets = packer.h264(&film(number), number * 3600);
            if number == at {
                let sent = packets.len();
                lose(&mut packets);
                lost = (sent - packets.len()) as u32;
            }
            reader.take(&packets);
        }
        let ticks: Vec<u32> = reader.frames.iter().map(|f| f.ticks / 3600).collect();
        let expected: Vec<u32> = (0..60).filter(|n| !(at..50).contains(n)).collect();
        assert_eq!(ticks, expected, "from picture {at}, {lost} lost");
        for frame in &reader.frames {
            let gap = (frame.ticks == 50 * 3600).then_some(lost);
            assert_eq!(frame.gap_before, gap, "picture {}", frame.ticks / 3600);
        }
        assert_eq!(reader.unpacker.dropped(), dropped);
        assert_eq!(reader.sequence.lost, lost);
    }
}

#[test]
fn nothing_is_shown_before_the_first_whole_picture() {
    let mut film = film_h264();
    let mut packer = Packer::new(96, 7, 1);
    let mut reader = Reader::new(H264);
    let mut first = true;
    for number in 0..27 {
        let mut packets = packer.h264(&film(number), number * 3600);
        if std::mem::take(&mut first) {
            // Whoever comes in the middle of a picture sees its last pieces.
            packets.drain(..packets.len() - 2);
        }
        reader.take(&packets);
    }
    let ticks: Vec<u32> = reader.frames.iter().map(|f| f.ticks / 3600).collect();
    assert_eq!(ticks, [25, 26]);
    // Nobody saw anything before it, so nothing is missing.
    assert_eq!(reader.frames[0].gap_before, None);
    assert_eq!(reader.unpacker.dropped(), 25);
}

/// The promise that nothing comes out of order is ours, where the stream says
/// nothing of it. One picture that breaks it, and it is taken back.
#[test]
fn a_picture_shown_before_its_predecessor_takes_the_promise_back() {
    use camera::h264::{Says, Writer};
    let mut writer = Writer::new(small(), 25).reordered().says(Says::Nothing);
    let sent = [
        (writer.key(&moment(0)), 0),
        (writer.next(&moment(2)), 2),
        (writer.between(&moment(1)), 1),
        (writer.key(&moment(3)), 3),
        (writer.next(&moment(4)), 4),
    ];
    let mut packer = Packer::new(96, 7, 1);
    let mut reader = Reader::new(H264);
    for (units, number) in sent {
        reader.take(&packer.h264(&units, number * 3600));
    }
    assert_eq!(reader.frames.len(), 5);
    let described = |at: usize| reader.frames[at].description.as_ref();
    let before = described(0).unwrap();
    assert!(!before.reordered && before.record != before.own_record);
    assert!((1..3).all(|at| described(at).is_none()));
    // A decoder can only be told with a picture it can begin with.
    let after = described(3).unwrap();
    assert!(after.reordered && after.record == after.own_record);
    assert_eq!(after.own_record, before.own_record);
    assert!(described(4).is_none());
}

#[test]
fn a_set_that_changes_between_whole_pictures_goes_along_with_its_picture() {
    let mut film = film_h264();
    let mut packer = Packer::new(96, 7, 1);
    let mut reader = Reader::new(H264);
    // A picture set with the number 5.
    let new = Bytes::from_static(&[0x68, 0x36, 0x80]);
    for number in 0..30 {
        let mut sent = film(number);
        if number == 3 {
            sent.insert(0, new.clone());
        }
        reader.take(&packer.h264(&sent, number * 3600));
        let frame = reader.frames.pop().unwrap();
        let has_it = units(&frame.body).contains(&new.to_vec());
        assert_eq!(has_it, number == 3, "picture {number}");
        // What begins with the next whole picture knows it from the start.
        assert_eq!(frame.description.is_some(), number == 0 || number == 25);
        if let Some(description) = frame.description {
            let knows = description.own_record.windows(3).any(|set| set == new);
            assert_eq!(knows, number == 25);
        }
    }
}

/// Faults seen in recordings of cameras, each made here out of our own film.
#[test]
fn what_cameras_make_of_the_standard_is_read_all_the_same() {
    type Fault = fn(&mut Vec<Vec<u8>>);
    let faults: [(&str, Fault); 8] = [
        ("the marker is never set", |packets| {
            packets.iter_mut().for_each(|packet| packet[1] &= 0x7f);
        }),
        ("the marker stands on parameter sets", |packets| {
            packets[0][1] |= 0x80;
        }),
        ("the marker stands in the middle of a unit", |packets| {
            packets.iter_mut().for_each(|packet| packet[1] |= 0x80);
        }),
        ("the last piece does not say that it is", |packets| {
            for packet in packets {
                if packet[12] & 0x1f == 28 {
                    packet[13] &= 0xbf;
                }
            }
        }),
        ("the type changes from piece to piece", |packets| {
            for packet in packets.iter_mut().skip(2) {
                if packet[12] & 0x1f == 28 {
                    packet[13] = packet[13] & 0xe0 | 1;
                }
            }
        }),
        ("a reserved bit is set", |packets| {
            for packet in packets {
                if packet[12] & 0x1f == 28 {
                    packet[13] |= 0x20;
                }
            }
        }),
        ("empty packets and pieces between the others", |packets| {
            let mut all = Vec::new();
            for packet in packets.drain(..) {
                let empty = |payload: &[u8]| [&packet[..12], payload].concat();
                all.push([&empty(&[])[..], &[]].concat());
                if packet[12] & 0x1f == 28 && packet[13] & 0x80 == 0 {
                    all.push(empty(&[packet[12], packet[13] & 0x1f]));
                }
                all.push(packet);
            }
            let last = all.len() - 1;
            for packet in &mut all[..last] {
                packet[1] &= 0x7f;
            }
            *packets = all;
        }),
        ("several units with start codes in one packet", |packets| {
            // The first packet holds both sets, each with its length.
            if packets[0][12] & 0x1f == 24 {
                let mut run = packets[0][..12].to_vec();
                let mut rest = &packets[0][13..];
                while let Some((length, after)) = rest.split_first_chunk::<2>() {
                    let (unit, after) = after.split_at(usize::from(u16::from_be_bytes(*length)));
                    if run.len() > 12 {
                        run.extend_from_slice(&[0, 0, 0, 1]);
                    }
                    run.extend_from_slice(unit);
                    rest = after;
                }
                packets[0] = run;
            }
        }),
    ];
    for (name, fault) in faults {
        let mut film = film_h264();
        let mut packer = Packer::new(96, 7, 1);
        let mut reader = Reader::new(H264);
        let mut sent = Vec::new();
        let mut number_of = 1_u16;
        for number in 0..30 {
            let units = film(number);
            let mut packets = packer.h264(&units, number * 3600);
            fault(&mut packets);
            for packet in &mut packets {
                packet[2..4].copy_from_slice(&number_of.to_be_bytes());
                number_of += 1;
            }
            reader.take(&packets);
            sent.push(units.last().unwrap().to_vec());
        }
        let mut frames = std::mem::take(&mut reader.frames);
        reader.unpacker.end(&mut frames).unwrap();
        let got: Vec<Vec<u8>> = frames.iter().map(|f| units(&f.body).concat()).collect();
        assert!(got == sent, "{name}: {} of 30 pictures", got.len());
        assert_eq!(reader.unpacker.dropped(), 0, "{name}");
    }
}

/// Pictures coded by x264 and x265 and packed by ffmpeg, with their parameter
/// sets in the description and nowhere else. The sums are those of ffmpeg's
/// files, taken apart by a few lines of another language: all units without
/// the sets, each with its length before it.
#[test]
fn pictures_of_another_program_come_out_as_they_went_in() {
    type Film<'a> = (&'a [u8], &'a [u8], &'a str, u64);
    let films: [Film<'_>; 3] = [
        (
            include_bytes!("../tests/streams/h264.sdp"),
            include_bytes!("../tests/streams/h264.rtp"),
            "avc1.64000C",
            0x9888_be1a_08fc_c7d6,
        ),
        (
            include_bytes!("../tests/streams/between.sdp"),
            include_bytes!("../tests/streams/between.rtp"),
            "avc1.64000C",
            0x52b9_a846_ab41_1878,
        ),
        (
            include_bytes!("../tests/streams/h265.sdp"),
            include_bytes!("../tests/streams/h265.rtp"),
            "hvc1.1.6.L30.90",
            0xc957_d7ae_14f5_f0ff,
        ),
    ];
    for (description, stream, name, sum) in films {
        let mut reader = Reader::new(std::str::from_utf8(description).unwrap());
        // The sets stand in the description too: a page could prepare its
        // decoder before the first packet.
        let early = reader.unpacker.description().unwrap();
        assert_eq!(early.name, name);
        let packets: Vec<Vec<u8>> = crate::testkit::interleaved(stream)
            .filter(|(channel, _)| *channel == 0)
            .map(|(_, packet)| packet.to_vec())
            .collect();
        reader.take(&packets);
        let frames = &reader.frames;
        assert_eq!(frames.len(), 14, "{name}");
        let keys: Vec<usize> = (0..14).filter(|&n| frames[n].kind == Kind::Key).collect();
        assert_eq!(keys, [0, 7]);
        let all: Vec<u8> = frames.iter().flat_map(|f| f.body.to_vec()).collect();
        assert_eq!(fnv(&all), sum, "{name}");
        assert_eq!(reader.unpacker.dropped(), 0);

        let said = frames[0].description.as_ref().unwrap();
        assert_eq!((said.width, said.height), (176, 144));
        // Of H.265 it is not read: it stands behind lists nothing else needs.
        let fps = name.starts_with("avc1").then_some(10.0);
        assert_eq!(said.fps, fps);
        assert_eq!(said.name, name);
        assert!(frames[1..].iter().all(|frame| frame.description.is_none()));
        // Pictures between others arrive before the ones they stand behind.
        let ticks: Vec<u32> = frames
            .iter()
            .map(|f| f.ticks.wrapping_sub(frames[0].ticks))
            .collect();
        let shown: Vec<u32> = ticks
            .iter()
            .map(|ticks| (*ticks as i32 / 9000) as u32)
            .collect();
        assert_eq!(said.reordered, !shown.is_sorted(), "{shown:?}");
        let mut every = shown.clone();
        every.sort_unstable();
        assert_eq!(every, (0..14).collect::<Vec<_>>());
    }
}

/// The same for JPEG: the tables that are not sent (RFC 2435) are made anew,
/// and the scan is ffmpeg's.
#[test]
fn a_jpeg_of_another_program_comes_out_with_its_tables() {
    let mut reader =
        Reader::new(std::str::from_utf8(include_bytes!("../tests/streams/jpeg.sdp")).unwrap());
    let packets: Vec<Vec<u8>> =
        crate::testkit::interleaved(include_bytes!("../tests/streams/jpeg.rtp"))
            .filter(|(channel, _)| *channel == 0)
            .map(|(_, packet)| packet.to_vec())
            .collect();
    reader.take(&packets);
    assert_eq!(reader.frames.len(), 2);
    for (frame, (length, sum)) in std::iter::zip(
        &reader.frames,
        [(3380, 0x43c5_ea01_80d9_28c4), (3502, 0x8970_f869_082c_3fda)],
    ) {
        assert_eq!(jpeg::size(&frame.body), Some((176, 144)));
        let scan = &frame.body[frame.body.len() - length..];
        assert_eq!(fnv(scan), sum);
    }
}

/// A camera that sets the marker behind every slice: the first picture is
/// given out half, and that is the only one.
#[test]
fn a_marker_in_the_middle_of_a_picture_is_believed_once() {
    // Two slices a picture, whole ones only: `first_mb` 0 and 5 behind the
    // head, type 7, set 0.
    let slice = |first: u32, fill: u8| {
        let mut w = bits::BitWriter::new();
        w.bits(0x65, 8);
        w.ue(first);
        w.ue(7);
        w.ue(0);
        w.bits(u32::from(fill), 8);
        w.finish()
    };
    let [sps, pps] = camera::h264::Writer::new(small(), 25).sets();
    let mut packer = Packer::new(96, 7, 1);
    let mut reader = Reader::new(H264);
    for number in 0..5_u8 {
        let ticks = u32::from(number) * 3600;
        let packets = [
            packer.whole(false, ticks, &sps),
            packer.whole(false, ticks, &pps),
            packer.whole(true, ticks, &slice(0, number + 1)),
            packer.whole(true, ticks, &slice(5, number + 1)),
        ];
        reader.take(&packets);
    }
    let mut frames = std::mem::take(&mut reader.frames);
    reader.unpacker.end(&mut frames).unwrap();
    let slices: Vec<(u32, usize)> = frames
        .iter()
        .map(|frame| (frame.ticks / 3600, units(&frame.body).len()))
        .collect();
    assert_eq!(slices, [(0, 1), (1, 2), (2, 2), (3, 2), (4, 2)]);
}

#[test]
fn a_form_nothing_here_reads_is_named_and_not_guessed() {
    let mut packer = Packer::new(96, 7, 1);
    let mut unpacker = Reader::new(H264).unpacker;
    let packet = packer.whole(true, 0, &hex("1d 0001 0002 6588"));
    let error = unpacker
        .packet(&Packet::read(&packet).unwrap(), None, &mut Vec::new())
        .unwrap_err();
    assert_eq!(error, Error::NotOffered(INTERLEAVED.to_owned()));

    for (line, word) in [
        (
            "m=video 0 RTP/AVP 96\na=rtpmap:96 H264/90000\na=fmtp:96 packetization-mode=2",
            "order",
        ),
        (
            "m=video 0 RTP/AVP 96\na=rtpmap:96 H265/90000\na=fmtp:96 sprop-max-don-diff=2",
            "order",
        ),
        ("m=video 0 RTP/AVP 96\na=rtpmap:96 MP4V-ES/90000", "MPEG-4"),
        ("m=audio 0 RTP/AVP 4", "G.723"),
        ("m=audio 0 RTP/AVP 97\na=rtpmap:97 AMR/8000", "AMR"),
        (
            "m=audio 0 RTP/AVP 97\na=rtpmap:97 mpeg4-generic/8000",
            "setup",
        ),
        (
            "m=application 0 RTP/AVP 107\na=rtpmap:107 vnd.onvif.metadata+gzip/90000",
            "GZIP",
        ),
    ] {
        let announced = Announcement::read(line.as_bytes()).unwrap();
        let section = &announced.sections[0];
        let Err(why) = Unpacker::new(section, &section.formats[0]) else {
            panic!("{line} was taken")
        };
        assert!(why.contains(word), "{line}: {why}");
    }
}
