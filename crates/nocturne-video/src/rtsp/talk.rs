//! Speaking through a camera (ONVIF Streaming Specification, 5.3): sound the
//! other way, in the connection the pictures come by.

use std::collections::VecDeque;
use std::time::Duration;

use bytes::{BufMut, BytesMut};
use tokio::time::Instant;

use crate::error::said;
use crate::rtp;
use crate::sdp::{Format, Section};
use crate::sound::{to_alaw, to_ulaw};

/// Samples a second, of ours and of every format that is taken here.
const RATE: u32 = 8000;
/// One packet: 20 ms, what RFC 3551 recommends and every camera takes.
const PACKET: usize = 160;
const STEP: Duration = Duration::from_millis(20);
/// Packets that may wait. More than a second behind, a voice is thrown away
/// from its beginning, or it would stay behind for the rest of the talk.
const MAX_WAITING: usize = 50;
/// Later than this, it was a silence: the pace begins anew instead of catching
/// up in a burst.
const LATE: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Coding {
    Alaw,
    Ulaw,
    /// Samples as they are, high byte first.
    Linear,
}

pub(super) struct Talk {
    pub(super) channel: u8,
    kind: u8,
    coding: Coding,
    number: u16,
    source: u32,
    /// The timestamp of the first packet, and when it went.
    ticks: u32,
    begun: Option<Instant>,
    /// Less than a packet.
    rest: Vec<i16>,
    waiting: VecDeque<Vec<u8>>,
    /// When the next packet is to go, if there is one by then.
    next: Option<Instant>,
}

/// The first format of a section we can speak in. `Err` with the sentence for
/// a person.
pub(super) fn format(section: &Section) -> Result<&Format, String> {
    let known = |format: &&Format| coding(format).is_some();
    section.formats.iter().find(known).ok_or_else(|| {
        let first = section.formats.first();
        let name = first.map_or_else(String::new, |format| said(format.name.as_bytes()));
        format!(
            "the camera wants to be spoken to in {name}, which nothing here writes; G.711 would do"
        )
    })
}

fn coding(format: &Format) -> Option<Coding> {
    let coding = match format.name.as_str() {
        "PCMA" => Coding::Alaw,
        "PCMU" => Coding::Ulaw,
        "L16" => Coding::Linear,
        _ => return None,
    };
    (format.clock == RATE && format.channels == 1).then_some(coding)
}

impl Talk {
    /// `source` is the number we speak under: any but the camera's own.
    pub(super) fn new(format: &Format, channel: u8, source: u32) -> Option<Self> {
        Some(Self {
            channel,
            kind: format.number,
            coding: coding(format)?,
            number: source as u16,
            source,
            ticks: source.rotate_left(7),
            begun: None,
            rest: Vec::new(),
            waiting: VecDeque::new(),
            next: None,
        })
    }

    /// Takes samples of 16 bits, 8,000 a second.
    pub(super) fn say(&mut self, samples: &[i16]) {
        self.rest.extend_from_slice(samples);
        let whole = self.rest.len() - self.rest.len() % PACKET;
        for packet in self.rest[..whole].chunks_exact(PACKET) {
            let samples = packet.iter();
            self.waiting.push_back(match self.coding {
                Coding::Alaw => samples.map(|&sample| to_alaw(sample)).collect(),
                Coding::Ulaw => samples.map(|&sample| to_ulaw(sample)).collect(),
                Coding::Linear => samples.flat_map(|sample| sample.to_be_bytes()).collect(),
            });
            if self.waiting.len() > MAX_WAITING {
                self.waiting.pop_front();
            }
        }
        self.rest.drain(..whole);
    }

    /// When the next packet has to go.
    pub(super) fn due(&self) -> Option<Instant> {
        self.waiting.front()?;
        // At once, when somebody begins to speak.
        Some(self.next.unwrap_or_else(Instant::now))
    }

    /// Writes the packet that is due. Without `room` it is left out, and its
    /// number with it: a voice that comes a minute late is no use to anybody.
    pub(super) fn send(&mut self, now: Instant, out: &mut BytesMut, room: bool) {
        let Some(sound) = self.waiting.pop_front() else {
            return;
        };
        let begun = *self.begun.get_or_insert(now);
        // The first after a silence is marked, and its time goes on by as
        // long as the silence was.
        let (due, begins) = match self.next {
            Some(due) if now <= due + LATE => (due, false),
            _ => (now, true),
        };
        let since = (due - begun).as_millis() as u64 * u64::from(RATE) / 1000;
        let ticks = self.ticks.wrapping_add(since as u32);
        self.next = Some(due + STEP);
        let number = self.number;
        self.number = number.wrapping_add(1);
        if !room {
            return;
        }
        out.put_slice(&[b'$', self.channel]);
        out.put_u16((rtp::HEAD + sound.len()) as u16);
        let mut head = Vec::with_capacity(rtp::HEAD);
        rtp::write(
            &mut head,
            begins,
            self.kind,
            number,
            ticks,
            self.source,
        );
        out.put_slice(&head);
        out.put_slice(&sound);
    }
}
