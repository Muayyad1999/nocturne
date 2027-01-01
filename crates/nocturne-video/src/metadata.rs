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
