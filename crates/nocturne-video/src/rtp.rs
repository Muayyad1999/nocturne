//! RTP and its reports (RFC 3550), as far as a viewer needs them, with what
//! ONVIF writes beside the pictures of a recording (Streaming Specification,
//! 6.3).

use chrono::{DateTime, TimeDelta, Utc};

/// One packet, taken apart and not copied.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Packet<'a> {
    /// For pictures: the last packet of one. Not every camera means that.
    pub(crate) marker: bool,
    /// The payload type, which names the coding by the stream's description.
    pub(crate) kind: u8,
    pub(crate) sequence: u16,
    pub(crate) timestamp: u32,
    /// Who sends (SSRC).
    pub(crate) source: u32,
    pub(crate) payload: &'a [u8],
    extension: Option<(u16, &'a [u8])>,
}

/// The length of the shortest packet: the head alone.
pub(crate) const HEAD: usize = 12;

/// The id of the extension that says when a picture of a recording was
/// filmed.
const REPLAY: u16 = 0xabac;
/// The ids of the extension that brings the head of a large JPEG picture: of
/// its first packet, and of the others.
const JPEG_FIRST: u16 = 0xffd8;
const JPEG_MORE: u16 = 0xffff;

impl<'a> Packet<'a> {
    /// `None` when it is no RTP packet, or breaks off.
    pub(crate) fn read(bytes: &'a [u8]) -> Option<Self> {
        let (head, rest) = bytes.split_first_chunk::<HEAD>()?;
        if head[0] >> 6 != 2 {
            return None;
        }
        let mut rest = rest.get(4 * usize::from(head[0] & 15)..)?;
        let mut extension = None;
        if head[0] & 0x10 != 0 {
            let (id, more) = extension_at(rest)?;
            extension = Some((id, more));
            rest = &rest[4 + more.len()..];
        }
        if head[0] & 0x20 != 0 && !rest.is_empty() {
            let filling = usize::from(rest[rest.len() - 1]);
            rest = &rest[..rest.len().checked_sub(filling)?];
        }
        Some(Self {
            marker: head[1] & 0x80 != 0,
            kind: head[1] & 0x7f,
            sequence: u16::from_be_bytes([head[2], head[3]]),
            timestamp: be32(&head[4..]),
            source: be32(&head[8..]),
            payload: rest,
            extension,
        })
    }

    /// What stands beside a picture of a recording.
    pub(crate) fn replay(&self) -> Option<Replay> {
        let (REPLAY, said) = self.extension? else {
            return None;
        };
        let (time, flags) = said.split_first_chunk::<8>()?;
        let &[flags, cseq, ..] = flags else {
            return None;
        };
        Some(Replay {
            filmed: moment(u64::from_be_bytes(*time)),
            last: flags & 0x10 != 0,
            asked_by: cseq,
        })
    }

    /// The head of a large JPEG picture, and whether this is its beginning. It
    /// can stand behind what is said about a recording (6.3.2).
    pub(crate) fn jpeg_head(&self) -> Option<(bool, &'a [u8])> {
        let (id, more) = match self.extension? {
            (REPLAY, said) => extension_at(said.get(12..)?)?,
            plain => plain,
        };
        match id {
            JPEG_FIRST => Some((true, more)),
            JPEG_MORE => Some((false, more)),
            _ => None,
        }
    }
}

/// An extension's id and content: 16 bits, a length in words, the words.
fn extension_at(bytes: &[u8]) -> Option<(u16, &[u8])> {
    let (&[a, b, c, d], rest) = bytes.split_first_chunk::<4>()?;
    let length = 4 * usize::from(u16::from_be_bytes([c, d]));
    Some((u16::from_be_bytes([a, b]), rest.get(..length)?))
}

fn be32(four: &[u8]) -> u32 {
    u32::from_be_bytes([four[0], four[1], four[2], four[3]])
}

/// What a recorder says beside a picture it plays back. It also marks key
/// pictures and the edges of holes; both are seen without it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Replay {
    /// When the picture was filmed.
    pub(crate) filmed: Option<DateTime<Utc>>,
    /// There is nothing more to play.
    pub(crate) last: bool,
    /// The lowest byte of the number of the request that asked for it.
    pub(crate) asked_by: u8,
}

/// A moment as NTP writes it: seconds since 1900 and a fraction in 32 bits
/// each.
///
/// `None` for the first half of the count. It belongs to the years before
/// 1968, and is what a camera without a clock sends: zero, or the seconds
/// since it was switched on, which the standard allows (RFC 3550, 6.4.1). The
/// count begins anew in February 2036; reading those years takes one line
/// here.
pub(crate) fn moment(ntp: u64) -> Option<DateTime<Utc>> {
    let seconds = i64::try_from(ntp >> 32).ok()?;
    if seconds < 1 << 31 {
        return None;
    }
    let micros = ((ntp & 0xffff_ffff) * 1_000_000) >> 32;
    DateTime::from_timestamp(seconds - SINCE_1900, 0)?
        .checked_add_signed(TimeDelta::microseconds(i64::try_from(micros).ok()?))
}

/// The same the other way round, for the camera.
#[cfg(any(test, feature = "camera"))]
pub(crate) fn ntp(at: DateTime<Utc>) -> u64 {
    let seconds = (at.timestamp() + SINCE_1900) as u64;
    (seconds << 32) | ((u64::from(at.timestamp_subsec_micros()) << 32) / 1_000_000)
}

/// Seconds from 1900 to 1970.
const SINCE_1900: i64 = 2_208_988_800;

/// What the camera's own reports say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Said {
    /// Which moment belongs to which timestamp (sender report).
    Clock {
        source: u32,
        at: Option<DateTime<Utc>>,
        ntp: u64,
        timestamp: u32,
    },
    /// The sender goes.
    Bye,
}

/// The kinds of report (RFC 3550, 12.1).
const SENDER: u8 = 200;
const RECEIVER: u8 = 201;
const WORDS: u8 = 202;
const BYE: u8 = 203;

/// Whether these bytes are reports and not a packet: some devices send both on
/// one channel. The numbers of the reports are no payload types anybody uses
/// (RFC 5761, 4).
pub(crate) fn is_report(bytes: &[u8]) -> bool {
    bytes.len() >= 4 && bytes[0] >> 6 == 2 && (SENDER..=207).contains(&bytes[1])
}

/// Reads a chain of reports.
pub(crate) fn reports(mut bytes: &[u8]) -> impl Iterator<Item = Said> + '_ {
    std::iter::from_fn(move || {
        while let Some((&[head, kind, high, low], _)) = bytes.split_first_chunk::<4>() {
            if head >> 6 != 2 {
                return None;
            }
            let length = 4 * (usize::from(u16::from_be_bytes([high, low])) + 1);
            let report = bytes.get(..length)?;
            bytes = &bytes[length..];
            match kind {
                SENDER if report.len() >= 20 => {
                    let ntp = u64::from(be32(&report[8..])) << 32 | u64::from(be32(&report[12..]));
                    return Some(Said::Clock {
                        source: be32(&report[4..]),
                        at: moment(ntp),
                        ntp,
                        timestamp: be32(&report[16..]),
                    });
                }
                BYE => return Some(Said::Bye),
                _ => {}
            }
        }
        None
    })
}

/// Our own report: "still here, and this much has arrived". Cameras take it as
/// a sign of life (ONVIF Streaming, 5.2.2.2).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Arrived {
    /// Whom it is about, and who we are.
    pub(crate) source: u32,
    pub(crate) viewer: u32,
    pub(crate) highest: u32,
    pub(crate) lost: u32,
    /// The middle 32 bits of the NTP time in the last report of the camera,
    /// and how long ago it came, in 1/65,536 s.
    pub(crate) last_report: u32,
    pub(crate) since: u32,
}

impl Arrived {
    pub(crate) fn report(&self) -> Vec<u8> {
        let mut report = vec![0x81, RECEIVER, 0, 7];
        for word in [
            self.viewer,
            self.source,
            // The share lost since the last report: always 0, for nobody here
            // wants a camera to send less because of it.
            self.lost.min(0x7f_ffff),
            self.highest,
            0,
            self.last_report,
            self.since,
        ] {
            report.extend_from_slice(&word.to_be_bytes());
        }
        // Every report has to come with a name (6.1). Ours is the number the
        // viewer has anyway: nothing about a person or a computer.
        let name = format!("{:08x}", self.viewer);
        let words = [0x81, WORDS, 0, 4];
        report.extend_from_slice(&words);
        report.extend_from_slice(&self.viewer.to_be_bytes());
        report.extend_from_slice(&[1, name.len() as u8]);
        report.extend_from_slice(name.as_bytes());
        // Up to the next word, and one zero at least that ends the list.
        report.extend_from_slice(&[0, 0]);
        report
    }
}

/// Writes one packet.
pub(crate) fn write(
    out: &mut Vec<u8>,
    marker: bool,
    kind: u8,
    sequence: u16,
    timestamp: u32,
    source: u32,
) {
    out.extend_from_slice(&[0x80, u8::from(marker) << 7 | kind & 0x7f]);
    out.extend_from_slice(&sequence.to_be_bytes());
    out.extend_from_slice(&timestamp.to_be_bytes());
    out.extend_from_slice(&source.to_be_bytes());
}

/// Follows the numbers of the packets of one track.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Sequence {
    last: Option<u16>,
    /// How often the numbers began at 0 again.
    turns: u16,
    pub(crate) lost: u32,
}

/// What a packet's number says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// It follows the one before.
    Follows,
    /// So many are missing between the two.
    Missing(u32),
    /// It came before, or is far too late.
    Again,
    /// The counting began anew; how much is missing nobody knows.
    Anew,
}

/// A jump by more than this is another counting and no loss: 3,000 packets are
/// four megabytes, more than any camera holds back before it gives up. The
/// numbers are those of RFC 3550, appendix A.1.
const MAX_LOST: i32 = 3000;
const MAX_LATE: i32 = 100;

impl Sequence {
    pub(crate) fn step(&mut self, number: u16) -> Step {
        let Some(last) = self.last else {
            self.last = Some(number);
            return Step::Follows;
        };
        let ahead = i32::from(number.wrapping_sub(last).wrapping_sub(1) as i16);
        let step = match ahead {
            0 => Step::Follows,
            1..MAX_LOST => Step::Missing(ahead.unsigned_abs()),
            _ if (-MAX_LATE..0).contains(&ahead) => return Step::Again,
            _ => Step::Anew,
        };
        if step != Step::Anew {
            self.lost = self.lost.saturating_add(ahead.unsigned_abs());
            self.turns = self.turns.wrapping_add(u16::from(number < last));
        }
        self.last = Some(number);
        step
    }

    /// Whether anything came.
    pub(crate) fn begun(&self) -> bool {
        self.last.is_some()
    }

    /// What comes next belongs to another place of the film and may have any
    /// number.
    pub(crate) fn anew(&mut self) {
        self.last = None;
    }

    /// The highest number so far, with how often they began again.
    pub(crate) fn highest(&self) -> u32 {
        u32::from(self.turns) << 16 | u32::from(self.last.unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::testkit::hex;

    #[test]
    fn a_packet_is_read_with_everything_that_can_stand_in_its_head() {
        let plain = hex("80e0 0007 00015f90 11223344 65aabb");
        let packet = Packet::read(&plain).unwrap();
        assert!(packet.marker);
        assert_eq!((packet.kind, packet.sequence), (96, 7));
        assert_eq!((packet.timestamp, packet.source), (90_000, 0x1122_3344));
        assert_eq!(packet.payload, [0x65, 0xaa, 0xbb]);
        assert_eq!(packet.replay(), None);

        // Two sources that helped, an extension of one word, three bytes of
        // filling.
        let full =
            hex("b2 60 0007 00015f90 11223344 0000000100000002 bede0001 01020304 65aa 000003");
        let packet = Packet::read(&full).unwrap();
        assert_eq!(packet.payload, [0x65, 0xaa]);
        assert!(!packet.marker);

        for broken in [
            &full[..11],
            &full[..16],
            &full[..22],
            &hex("40e0 0007 00015f90 11223344 65")[..],
            // More filling than there is packet.
            &hex("a0e0 0007 00015f90 11223344 09"),
            // An extension longer than the rest.
            &hex("90e0 0007 00015f90 11223344 abacffff 00"),
        ] {
            assert!(Packet::read(broken).is_none(), "{broken:02x?}");
        }
    }

    #[test]
    fn a_recorder_says_when_a_picture_was_filmed_and_which_is_the_last() {
        let filmed =
            Utc.with_ymd_and_hms(2026, 12, 25, 9, 30, 0).unwrap() + TimeDelta::milliseconds(480);
        let mut bytes = hex("90e0 0007 00015f90 11223344 abac0003");
        bytes.extend_from_slice(&ntp(filmed).to_be_bytes());
        bytes.extend_from_slice(&hex("e0 2a 0000 65"));
        let packet = Packet::read(&bytes).unwrap();
        let replay = packet.replay().unwrap();
        let off = replay.filmed.unwrap() - filmed;
        assert!(off.abs() <= TimeDelta::microseconds(1), "{off}");
        assert_eq!(
            replay,
            Replay {
                filmed: replay.filmed,
                last: false,
                asked_by: 42
            }
        );
        assert_eq!(packet.jpeg_head(), None);
        bytes[24] = 0x10;
        assert!(Packet::read(&bytes).unwrap().replay().unwrap().last);

        // The head of a large JPEG picture, alone and behind the other.
        let alone = hex("90e0 0007 00015f90 11223344 ffd80001 ffc00011 65");
        let alone = Packet::read(&alone).unwrap();
        assert_eq!(alone.jpeg_head(), Some((true, &hex("ffc00011")[..])));
        let mut both = hex("90e0 0007 00015f90 11223344 abac0005");
        both.extend_from_slice(&hex("0000000000000000 002a0000 ffff0001 01020304 65"));
        let both = Packet::read(&both).unwrap();
        assert_eq!(both.jpeg_head(), Some((false, &[1, 2, 3, 4][..])));
        assert_eq!(both.payload, [0x65]);
        assert_eq!(both.replay().unwrap().filmed, None, "no clock, no time");
    }

    #[test]
    fn a_camera_without_a_clock_says_no_time() {
        assert_eq!(moment(0), None);
        // Up for a day.
        assert_eq!(moment(86_400 << 32), None);
        let at = Utc.with_ymd_and_hms(2026, 12, 25, 14, 7, 32).unwrap();
        assert_eq!(moment(ntp(at)), Some(at));
        // A clock that starts in 1970 or 2000 is a clock, and wrong.
        let early = Utc.with_ymd_and_hms(1970, 1, 1, 0, 0, 9).unwrap();
        assert_eq!(moment(ntp(early)), Some(early));
    }

    #[test]
    fn reports_are_read_one_behind_the_other() {
        let at = Utc.with_ymd_and_hms(2026, 12, 25, 14, 7, 32).unwrap();
        let mut chain = hex("80c80006 11223344");
        chain.extend_from_slice(&ntp(at).to_be_bytes());
        chain.extend_from_slice(&hex("00015f90 00000001 00000002"));
        chain.extend_from_slice(&hex("81ca0002 11223344 01016100"));
        chain.extend_from_slice(&hex("81cb0001 11223344"));
        assert!(is_report(&chain));
        let said: Vec<Said> = reports(&chain).collect();
        assert_eq!(
            said,
            [
                Said::Clock {
                    source: 0x1122_3344,
                    at: Some(at),
                    ntp: ntp(at),
                    timestamp: 90_000
                },
                Said::Bye
            ]
        );
        for cut in 0..chain.len() {
            // Whatever breaks off is not read; nothing else happens.
            let _ = reports(&chain[..cut]).count();
        }
        assert!(!is_report(&hex("80e0 0007 00015f90 11223344")));
    }

    /// Checked against the figures in RFC 3550, 6.4.2 and 6.5.
    #[test]
    fn our_report_is_one_a_camera_can_read() {
        let report = Arrived {
            source: 0x1122_3344,
            viewer: 0xaabb_ccdd,
            highest: 0x0001_0005,
            lost: 3,
            last_report: 0x5566_7788,
            since: 65_536,
        }
        .report();
        assert_eq!(
            report,
            hex(
                "81c90007 aabbccdd 11223344 00000003 00010005 00000000 55667788 00010000
                 81ca0004 aabbccdd 0108 6161626263636464 0000"
            )
        );
        assert_eq!(report.len() % 4, 0);
        assert_eq!(reports(&report).count(), 0, "it says nothing about a clock");
    }

    #[test]
    fn numbers_that_are_missing_are_counted_and_a_new_count_is_no_loss() {
        let mut sequence = Sequence::default();
        let mut steps =
            |numbers: &[u16]| -> Vec<Step> { numbers.iter().map(|&n| sequence.step(n)).collect() };
        let follows = Step::Follows;
        // Any number can be the first.
        assert_eq!(steps(&[65_534, 65_535]), [follows, follows]);
        assert_eq!(
            steps(&[1, 1, 0]),
            [Step::Missing(1), Step::Again, Step::Again]
        );
        assert_eq!(steps(&[2, 12]), [follows, Step::Missing(9)]);
        assert_eq!(steps(&[40_000, 40_001]), [Step::Anew, follows]);
        assert_eq!((sequence.lost, sequence.highest()), (10, 1 << 16 | 40_001));
    }
}
