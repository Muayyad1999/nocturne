//! Cuts into packets what the camera sends.

#[cfg(any(test, feature = "testing"))]
use bytes::Bytes;

use super::jpeg;

/// The largest payload: what fits into a frame of Ethernet beside the heads of
/// IP, TCP, the RTSP connection and RTP.
const MOST: usize = 1400;

/// The packets of one track.
#[derive(Clone, Debug)]
pub(crate) struct Packer {
    /// The payload type.
    pub(crate) kind: u8,
    pub(crate) source: u32,
    pub(crate) sequence: u16,
    /// What stands beside the first packet of every picture of a recording.
    pub(crate) beside: Option<[u8; 12]>,
}

impl Packer {
    pub(crate) fn new(kind: u8, source: u32, sequence: u16) -> Self {
        Self {
            kind,
            source,
            sequence,
            beside: None,
        }
    }

    fn packet(
        &mut self,
        marker: bool,
        ticks: u32,
        extension: Option<(u16, &[u8])>,
        payload: &[&[u8]],
    ) -> Vec<u8> {
        let mut packet =
            Vec::with_capacity(12 + payload.iter().map(|part| part.len()).sum::<usize>());
        crate::rtp::write(
            &mut packet,
            marker,
            self.kind,
            self.sequence,
            ticks,
            self.source,
        );
        self.sequence = self.sequence.wrapping_add(1);
        if let Some((id, words)) = extension {
            packet[0] |= 0x10;
            packet.extend_from_slice(&id.to_be_bytes());
            packet.extend_from_slice(&(words.len() as u16 / 4).to_be_bytes());
            packet.extend_from_slice(words);
        }
        payload
            .iter()
            .for_each(|part| packet.extend_from_slice(part));
        packet
    }

    /// The extension of the first packet, once a picture.
    fn first(&mut self) -> Option<(u16, Vec<u8>)> {
        self.beside.take().map(|said| (0xabac, said.to_vec()))
    }

    /// A picture of H.264 (RFC 6184): what fits goes alone or, as many as fit
    /// together, in one packet; what does not is cut.
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn h264(&mut self, units: &[Bytes], ticks: u32) -> Vec<Vec<u8>> {
        self.units(units, ticks, |unit| {
            (
                vec![unit[0] & 0xe0 | 24],
                vec![unit[0] & 0xe0 | 28, unit[0] & 0x1f],
                1,
            )
        })
    }

    /// The same for H.265 (RFC 7798).
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn h265(&mut self, units: &[Bytes], ticks: u32) -> Vec<Vec<u8>> {
        self.units(units, ticks, |unit| {
            (
                vec![48 << 1, 1],
                vec![49 << 1, unit[1], unit[0] >> 1 & 0x3f],
                2,
            )
        })
    }

    /// `heads` gives for a unit the head of a packet with several, that of a
    /// packet with a piece, and the length of the unit's own head.
    #[cfg(any(test, feature = "testing"))]
    fn units(
        &mut self,
        units: &[Bytes],
        ticks: u32,
        heads: impl Fn(&Bytes) -> (Vec<u8>, Vec<u8>, usize),
    ) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        let mut rest = units;
        while let Some(unit) = rest.first() {
            let extension = self.first();
            let extension = extension.as_ref().map(|(id, words)| (*id, &words[..]));
            let (several, piece, own) = heads(unit);
            let mut size = several.len();
            let together = rest
                .iter()
                .take_while(|unit| {
                    size += 2 + unit.len();
                    size <= MOST
                })
                .count();
            if together > 1 {
                let (now, later) = rest.split_at(together);
                rest = later;
                let mut packet = several;
                for unit in now {
                    packet.extend_from_slice(&(unit.len() as u16).to_be_bytes());
                    packet.extend_from_slice(unit);
                }
                packets.push(self.packet(rest.is_empty(), ticks, extension, &[&packet]));
                continue;
            }
            rest = &rest[1..];
            if unit.len() <= MOST {
                packets.push(self.packet(rest.is_empty(), ticks, extension, &[unit]));
                continue;
            }
            let pieces = unit[own..].chunks(MOST - piece.len());
            let last = pieces.len() - 1;
            for (number, part) in pieces.enumerate() {
                let mut head = piece.clone();
                if let Some(what) = head.last_mut() {
                    *what |= u8::from(number == 0) << 7 | u8::from(number == last) << 6;
                }
                packets.push(self.packet(
                    number == last && rest.is_empty(),
                    ticks,
                    extension.filter(|_| number == 0),
                    &[&head, part],
                ));
            }
        }
        packets
    }

    /// A JPEG picture (RFC 2435). The size is what its head says. One too large for the fields of its head, or
    /// of an odd size, brings the head of the file along (ONVIF Streaming,
    /// 5.1.4).
    pub(crate) fn jpeg(
        &mut self,
        (width, height): (u32, u32),
        scan: &[u8],
        ticks: u32,
    ) -> Vec<Vec<u8>> {
        let side = |points: u32| {
            (points.is_multiple_of(8) && points <= 2040).then_some((points / 8) as u8)
        };
        let sides = side(width).zip(side(height));
        let mut large = Vec::new();
        if sides.is_none() {
            let frame = jpeg::frame(width, height);
            large.extend_from_slice(&[0xff, 0xc0, 0, frame.len() as u8 + 2]);
            large.extend_from_slice(&frame);
            // Filling up to a whole word, which a file may have before any
            // marker.
            while large.len() % 4 != 0 {
                large.push(0xff);
            }
        }
        let (across, down) = sides.unwrap_or((0, 0));
        let mut packets = Vec::new();
        let mut offset = 0_usize;
        let pieces = scan.chunks(MOST - 8 - 4 - jpeg::TABLES.len());
        let last = pieces.len() - 1;
        for (number, piece) in pieces.enumerate() {
            // Kind 1 is colour at half of both sides, quality 255 "with its
            // own tables".
            let mut head = vec![0];
            head.extend_from_slice(&(offset as u32).to_be_bytes()[1..]);
            head.extend_from_slice(&[1, 255, across, down]);
            let mut extension = None;
            if number == 0 {
                head.extend_from_slice(&[0, 0, 0, jpeg::TABLES.len() as u8]);
                head.extend_from_slice(&jpeg::TABLES);
                extension = match (self.first(), large.is_empty()) {
                    (None, false) => Some((0xffd8, large.clone())),
                    (Some((id, mut words)), false) => {
                        words.extend_from_slice(&[0xff, 0xd8, 0, (large.len() / 4) as u8]);
                        words.extend_from_slice(&large);
                        Some((id, words))
                    }
                    (said, true) => said,
                };
            }
            let extension = extension.as_ref().map(|(id, words)| (*id, &words[..]));
            packets.push(self.packet(number == last, ticks, extension, &[&head, piece]));
            offset += piece.len();
        }
        packets
    }

    /// Anything that fits into one packet.
    pub(crate) fn whole(&mut self, marker: bool, ticks: u32, body: &[u8]) -> Vec<u8> {
        let extension = self.first();
        let extension = extension.as_ref().map(|(id, words)| (*id, &words[..]));
        self.packet(marker, ticks, extension, &[body])
    }
}
