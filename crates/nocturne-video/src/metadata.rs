//! What a camera says about what it sees, in XML (ONVIF Streaming
//! Specification, 5.1.2.1): documents, cut into packets.

use std::sync::Arc;

use bytes::{Bytes, BytesMut};

use crate::media::{Codec, Description, Kind};
use crate::rtp::Packet;
use crate::unpack::Frame;

/// The longest document that is kept. One with a hundred objects has 60 KB.
const MAX_DOCUMENT: usize = 1024 * 1024;

#[derive(Default)]
pub(crate) struct Unpacker {
    open: BytesMut,
    ticks: u32,
    /// The rest of the present document is thrown away.
    broken: bool,
    said: bool,
    missing: Option<u32>,
    pub(crate) dropped: u64,
}

impl Unpacker {
    pub(crate) fn anew(&mut self) {
        self.open.clear();
        self.broken = false;
        self.missing = None;
    }

    pub(crate) fn packet(
        &mut self,
        packet: &Packet<'_>,
        missing: Option<u32>,
        out: &mut Vec<Frame>,
    ) {
        if let Some(missing) = missing {
            self.missing = Some(self.missing.unwrap_or(0).saturating_add(missing));
            self.broken = true;
        }
        if self.open.is_empty() {
            self.ticks = packet.timestamp;
        }
        if self.open.len() + packet.payload.len() > MAX_DOCUMENT {
            self.broken = true;
        }
        if self.broken {
            self.open.clear();
        } else {
            self.open.extend_from_slice(packet.payload);
        }
        // Only the marker ends a document; a new timestamp may come in its
        // middle.
        if !packet.marker {
            return;
        }
        let document = self.open.split().freeze();
        // The first packet we get can be the middle of a document.
        let begins = document.trim_ascii_start().first() == Some(&b'<');
        if std::mem::take(&mut self.broken) || !begins {
            self.dropped += 1;
            return;
        }
        let first = !std::mem::replace(&mut self.said, true);
        out.push(Frame {
            kind: Kind::Metadata,
            ticks: self.ticks,
            gap_before: self.missing.take().filter(|_| !first),
            description: first.then(|| {
                Arc::new(Description {
                    epoch: 1,
                    codec: Codec::Xml,
                    name: "xml".to_owned(),
                    record: Bytes::new(),
                    own_record: Bytes::new(),
                    width: 0,
                    height: 0,
                    fps: None,
                    rate: 0,
                    channels: 0,
                    reordered: false,
                })
            }),
            body: document,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::packet;

    /// What comes out of packets, each with its text, whether it ends a
    /// document, and how many were lost before it.
    fn read(packets: &[(&str, bool, Option<u32>)]) -> (Vec<(String, Option<u32>)>, u64) {
        let mut unpacker = Unpacker::default();
        let mut out = Vec::new();
        for (number, &(text, ends, missing)) in packets.iter().enumerate() {
            let mut bytes = packet(107, number as u16, 9000, text.as_bytes());
            if !ends {
                bytes[1] &= 0x7f;
            }
            unpacker.packet(&Packet::read(&bytes).unwrap(), missing, &mut out);
        }
        let read = out
            .iter()
            .map(|frame| {
                let text = String::from_utf8_lossy(&frame.body).into_owned();
                (text, frame.gap_before)
            })
            .collect();
        (read, unpacker.dropped)
    }

    #[test]
    fn a_document_comes_whole_or_not_at_all() {
        // Whoever comes in the middle of one sees its end first.
        let (read, dropped) = read(&[
            ("lass=\"1\"/></a>", true, None),
            ("<a>", false, None),
            ("one</a>", true, None),
            ("<a>", false, None),
            ("lost</a>", true, Some(2)),
            (" <a>two</a>", true, None),
        ]);
        let expected = [("<a>one</a>", None), (" <a>two</a>", Some(2))];
        assert_eq!(read, expected.map(|(text, gap)| (text.to_owned(), gap)));
        assert_eq!(dropped, 2);
    }

    #[test]
    fn a_document_without_end_is_not_kept() {
        let part = "<".repeat(1000);
        let mut packets = vec![(part.as_str(), false, None); 1200];
        packets.extend([("</a>", true, None), ("<b/>", true, None)]);
        let (read, dropped) = read(&packets);
        assert_eq!(read, [("<b/>".to_owned(), None)]);
        assert_eq!(dropped, 1);
    }
}
