//! Sound: out of packets, and between the ways to write a sample.
//!
//! What a browser or a file can hold passes as it came (G.711, AAC, Opus).
//! The rest that can be read without a codec library is made into plain
//! samples of 16 bits: linear sound of either byte order, and G.726. What
//! cannot be played is named, so that a person can choose another.

use std::sync::Arc;

use bytes::{BufMut, Bytes, BytesMut};

use crate::bits::{BitReader, BitWriter};
use crate::error::said;
use crate::media::{Codec, Description, Kind};
use crate::rtp::Packet;
use crate::sdp::Format;
use crate::unpack::Frame;

/// The largest piece of sound that is put together from several packets: an
/// AAC unit has at most 6,144 bits a channel, 8 channels at most.
const MAX_PIECE: usize = 8 * 1024;

/// Turns the packets of a track into pieces of sound.
pub(crate) struct Unpacker {
    way: Way,
    /// Ticks a second of the packets' timestamps.
    clock: u32,
    description: Arc<Description>,
    said: bool,
    missing: Option<u32>,
    /// A piece that comes in several packets.
    open: Option<(u32, usize, BytesMut)>,
}

enum Way {
    /// Every packet is a piece, as it is.
    Plain,
    /// Samples of 16 bits, the high byte first unless the sound says
    /// otherwise.
    Linear(ByteOrder),
    G726(Box<Adpcm>, Packing),
    /// AAC with a head in front of its units (RFC 3640), and what stands in
    /// that head.
    Aac(Head),
    /// AAC as broadcasting packs it (RFC 6416).
    Latm,
}

/// How many bits of a unit's head say its size, its number, and the step to
/// the next number.
#[derive(Clone, Copy)]
struct Head {
    size: u32,
    index: u32,
    delta: u32,
}

impl Unpacker {
    /// `Err` with the sentence for a person when nothing here plays it.
    pub(crate) fn new(format: &Format) -> Result<Self, String> {
        let mut description = Description {
            epoch: 1,
            codec: Codec::Pcm,
            name: "pcm-s16".to_owned(),
            record: Bytes::new(),
            own_record: Bytes::new(),
            width: 0,
            height: 0,
            fps: None,
            rate: format.clock,
            channels: format.channels.max(1),
            reordered: false,
        };
        let mut named = |codec, name: &str| {
            description.codec = codec;
            name.clone_into(&mut description.name);
        };
        let way = match format.name.as_str() {
            "PCMU" => {
                named(Codec::Ulaw, "ulaw");
                Way::Plain
            }
            "PCMA" => {
                named(Codec::Alaw, "alaw");
                Way::Plain
            }
            "OPUS" => {
                named(Codec::Opus, "opus");
                Way::Plain
            }
            "L16" => Way::Linear(ByteOrder::default()),
            "MPEG4-GENERIC" => {
                let mode = format.parameter("mode").unwrap_or("AAC-hbr");
                if !mode.to_ascii_lowercase().starts_with("aac") {
                    return Err(not_played(mode));
                }
                let config = format
                    .parameter("config")
                    .and_then(from_hex)
                    .ok_or("the camera's sound is AAC without the setup a decoder needs")?;
                describe_aac(&mut description, &config)?;
                // Without a word about it, the lengths every camera uses
                // (RFC 3640, 3.3.6).
                let bits = |name, usual| {
                    format
                        .parameter(name)
                        .and_then(|value| value.parse().ok())
                        .filter(|&bits| bits <= 16)
                        .unwrap_or(usual)
                };
                // Units of one fixed size, which no camera sends: nothing in
                // the head would say where the next one begins.
                let size = bits("sizelength", 13);
                if size == 0 {
                    return Err(OTHER_AAC.to_owned());
                }
                Way::Aac(Head {
                    size,
                    index: bits("indexlength", 3),
                    delta: bits("indexdeltalength", 3),
                })
            }
            "MP4A-LATM" => {
                let config = format
                    .parameter("config")
                    .and_then(from_hex)
                    .and_then(|config| setup_in_latm(&config))
                    .filter(|_| format.parameter("cpresent") != Some("1"))
                    .ok_or(OTHER_AAC)?;
                describe_aac(&mut description, &config)?;
                Way::Latm
            }
            name => {
                let (name, packing) = match name.strip_prefix("AAL2-") {
                    Some(name) => (name, Packing::HighFirst),
                    None => (name, Packing::LowFirst),
                };
                let bits = match name {
                    "G726-16" => 2,
                    "G726-24" => 3,
                    // The same coding under its name from before 1990.
                    "G726-32" | "G721" => 4,
                    "G726-40" => 5,
                    _ => return Err(not_played(&format.name)),
                };
                Way::G726(Box::new(Adpcm::new(bits)), packing)
            }
        };
        Ok(Self {
            way,
            clock: format.clock,
            description: Arc::new(description),
            said: false,
            missing: None,
            open: None,
        })
    }

    pub(crate) fn description(&self) -> &Arc<Description> {
        &self.description
    }

    pub(crate) fn anew(&mut self) {
        self.open = None;
        self.missing = None;
    }

    pub(crate) fn packet(
        &mut self,
        packet: &Packet<'_>,
        missing: Option<u32>,
        out: &mut Vec<Frame>,
    ) {
        if let Some(missing) = missing {
            self.open = None;
            if self.said {
                self.missing = Some(self.missing.unwrap_or(0).saturating_add(missing));
            }
        }
        let payload = packet.payload;
        if payload.is_empty() {
            return;
        }
        let body = match &mut self.way {
            Way::Plain => Some(Bytes::copy_from_slice(payload)),
            Way::Linear(order) => Some(order.samples(payload)),
            Way::G726(state, packing) => Some(samples(state.decode(payload, *packing))),
            &mut Way::Aac(head) => return self.units(packet, head, out),
            Way::Latm => self.latm(packet),
        };
        if let Some(body) = body.filter(|body| !body.is_empty()) {
            self.give(packet.timestamp, body, out);
        }
    }

    fn give(&mut self, ticks: u32, body: Bytes, out: &mut Vec<Frame>) {
        let description = (!self.said).then(|| self.description.clone());
        self.said = true;
        out.push(Frame {
            kind: Kind::Sound,
            ticks,
            gap_before: self.missing.take(),
            description,
            body,
        });
    }

    /// Units of AAC: the length of all heads in bits, the heads, the units.
    fn units(&mut self, packet: &Packet<'_>, head: Head, out: &mut Vec<Frame>) {
        let Some((heads, mut data)) =
            packet
                .payload
                .split_first_chunk::<2>()
                .and_then(|(bits, rest)| {
                    rest.split_at_checked(usize::from(u16::from_be_bytes(*bits)).div_ceil(8))
                })
        else {
            return;
        };
        let bits = usize::from(u16::from_be_bytes([packet.payload[0], packet.payload[1]]));
        let mut r = BitReader::new(heads);
        // 1,024 samples a unit, 960 in a variant nobody uses in a camera.
        let step = 1024 * u64::from(self.clock) / u64::from(self.description.rate.max(1));
        let mut number = 0_u32;
        while r.at() < bits {
            let index = if number == 0 { head.index } else { head.delta };
            let (Some(size), Some(_)) = (r.bits(head.size), r.bits(index)) else {
                return;
            };
            let size = size as usize;
            let ticks = packet
                .timestamp
                .wrapping_add((u64::from(number) * step) as u32);
            number += 1;
            if size > data.len() {
                // One unit in several packets, each with the size of the whole.
                if number == 1 {
                    self.part(ticks, size, data, out);
                }
                return;
            }
            let (unit, rest) = data.split_at(size);
            data = rest;
            self.open = None;
            if size > 0 {
                self.give(ticks, Bytes::copy_from_slice(unit), out);
            }
        }
    }

    fn part(&mut self, ticks: u32, size: usize, data: &[u8], out: &mut Vec<Frame>) {
        if size > MAX_PIECE {
            return;
        }
        let (_, _, open) = match &mut self.open {
            Some(open) if open.0 == ticks && open.1 == size => open,
            open => open.insert((ticks, size, BytesMut::with_capacity(size))),
        };
        open.extend_from_slice(data);
        if open.len() >= size
            && let Some((_, _, mut whole)) = self.open.take()
        {
            whole.truncate(size);
            self.give(ticks, whole.freeze(), out);
        }
    }

    /// A unit whose length stands before it, as many 255 as fit into it and
    /// the rest (RFC 6416, 6.1), in one packet or in several.
    fn latm(&mut self, packet: &Packet<'_>) -> Option<Bytes> {
        let (_, _, open) = match &mut self.open {
            Some(open) if open.0 == packet.timestamp => open,
            open => open.insert((packet.timestamp, 0, BytesMut::new())),
        };
        if open.len() + packet.payload.len() > MAX_PIECE {
            self.open = None;
            return None;
        }
        open.extend_from_slice(packet.payload);
        if !packet.marker {
            return None;
        }
        let whole = self.open.take()?.2.freeze();
        let full = whole.iter().take_while(|&&byte| byte == 255).count();
        let size = 255 * full + usize::from(*whole.get(full)?);
        (whole.len() > full + size).then(|| whole.slice(full + 1..full + 1 + size))
    }
}

const OTHER_AAC: &str = "the camera's sound is AAC in a form nothing here reads";

fn not_played(name: &str) -> String {
    let name = match name {
        "G723" => "G.723",
        "G722" => "G.722",
        "G728" => "G.728",
        "G729" | "G729D" | "G729E" => "G.729",
        "MPA" => "MPEG audio",
        other => other,
    };
    let name = said(name.as_bytes());
    format!("the camera's sound is {name}, which nothing here plays; G.711 or AAC would do")
}

fn from_hex(digits: &str) -> Option<Vec<u8>> {
    let digits = digits.trim().as_bytes();
    // The setup of AAC has 2 to 7 bytes; an SDP line could bring any number.
    if digits.is_empty() || !digits.len().is_multiple_of(2) || digits.len() > 128 {
        return None;
    }
    digits
        .chunks_exact(2)
        .map(|pair| {
            let digit = |at: usize| char::from(pair[at]).to_digit(16);
            Some((digit(0)? << 4 | digit(1)?) as u8)
        })
        .collect()
}

/// Sample rates by their number (ISO/IEC 14496-3, table 1.18).
const RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];

/// What there is to say about AAC that is set up with this.
pub(crate) fn aac(setup: &[u8]) -> Result<Description, String> {
    let mut description = Description {
        epoch: 1,
        codec: Codec::Aac,
        name: String::new(),
        record: Bytes::new(),
        own_record: Bytes::new(),
        width: 0,
        height: 0,
        fps: None,
        rate: 0,
        channels: 1,
        reordered: false,
    };
    describe_aac(&mut description, setup)?;
    Ok(description)
}

/// Reads what AAC is set up with (`AudioSpecificConfig`, 1.6.2.1). It is
/// believed over what the stream's description says beside it.
fn describe_aac(description: &mut Description, config: &[u8]) -> Result<(), String> {
    let read = (|| {
        let mut r = BitReader::new(config);
        let kind = match r.bits(5)? {
            31 => 32 + r.bits(6)?,
            kind => kind,
        };
        let rate = match r.bits(4)? {
            15 => r.bits(24)?,
            number => *RATES.get(number as usize)?,
        };
        let channels = match r.bits(4)? {
            7 => 8,
            number => number as u8,
        };
        (rate > 0).then_some((kind, rate, channels))
    })();
    let (kind, rate, channels) =
        read.ok_or("the camera's sound is AAC with a setup that cannot be read")?;
    description.codec = Codec::Aac;
    description.name = format!("mp4a.40.{kind}");
    description.rate = rate;
    if channels > 0 {
        description.channels = channels;
    }
    description.record = Bytes::copy_from_slice(config);
    description.own_record = description.record.clone();
    Ok(())
}

/// Takes the setup of AAC out of the setup of LATM (`StreamMuxConfig`, ISO/IEC
/// 14496-3, 1.7.3), of the one form cameras use: one program, one layer, one
/// unit at a time.
fn setup_in_latm(config: &[u8]) -> Option<Vec<u8>> {
    let mut r = BitReader::new(config);
    // Version 0, all alike in time, one unit, one program, one layer.
    let (version, alike) = (r.flag()?, r.flag()?);
    let more = (r.bits(6)?, r.bits(4)?, r.bits(3)?);
    if version || !alike || more != (0, 0, 0) {
        return None;
    }
    let start = r.at();
    let kind = r.bits(5)?;
    if r.bits(4)? == 15 {
        r.skip(24)?;
    }
    r.skip(4)?;
    // Three flags, each of which would make the setup longer. How long it is
    // is said nowhere, so only the plain one can be taken out.
    if matches!(kind, 5 | 29 | 31) || r.bits(3)? != 0 {
        return None;
    }
    let mut setup = BitWriter::new();
    setup.copy(config, start, r.at() - start);
    Some(setup.into_bytes())
}

/// Plain samples as the bytes that leave this crate: low byte first.
fn samples(samples: impl Iterator<Item = i16>) -> Bytes {
    let mut bytes = BytesMut::new();
    samples.for_each(|sample| bytes.put_i16_le(sample));
    bytes.freeze()
}

/// In which order the two bytes of a sample come. The standard says the high
/// one first (RFC 3551, 4.5.11); some cameras do it the other way round, and
/// then every sound is a roar. It can be heard, and so it can be measured: in
/// the right order neighbouring samples lie close to each other.
#[derive(Default)]
struct ByteOrder {
    /// The steps between neighbours, added up for each reading.
    steps: (u64, u64),
    measured: u32,
}

/// Samples that are looked at before the order is taken as known, and by how
/// much one reading has to be smoother to count.
const MEASURED: u32 = 16_000;
const SMOOTHER: u64 = 4;

impl ByteOrder {
    fn samples(&mut self, payload: &[u8]) -> Bytes {
        let pairs = || payload.chunks_exact(2).map(|pair| [pair[0], pair[1]]);
        if self.measured < MEASURED {
            let mut last: Option<(i16, i16)> = None;
            for pair in pairs() {
                let read = (i16::from_be_bytes(pair), i16::from_le_bytes(pair));
                if let Some(last) = last {
                    self.steps.0 += u64::from(read.0.abs_diff(last.0));
                    self.steps.1 += u64::from(read.1.abs_diff(last.1));
                    self.measured += 1;
                }
                last = Some(read);
            }
        }
        let low_first = self.steps.0 > SMOOTHER * self.steps.1;
        samples(pairs().map(|pair| match low_first {
            true => i16::from_le_bytes(pair),
            false => i16::from_be_bytes(pair),
        }))
    }
}

/// G.711 to linear samples of 16 bits (ITU-T G.711, tables 1 and 2).
pub fn from_alaw(byte: u8) -> i16 {
    let byte = byte ^ 0x55;
    let step = i16::from(byte & 15) << 4;
    let size = match byte >> 4 & 7 {
        0 => step + 8,
        segment => (step + 0x108) << (segment - 1),
    };
    if byte & 0x80 == 0 { -size } else { size }
}

/// The same for µ-law.
pub fn from_ulaw(byte: u8) -> i16 {
    let byte = !byte;
    let size = ((i16::from(byte & 15) << 3) + 0x84) << (byte >> 4 & 7);
    if byte & 0x80 == 0 {
        size - 0x84
    } else {
        0x84 - size
    }
}

/// Linear samples to A-law, for speaking through the camera.
pub fn to_alaw(sample: i16) -> u8 {
    // 13 bits; a negative sample is mirrored so that the two halves meet at
    // zero, as the table has them.
    let (sign, size) = if sample < 0 {
        (0, !sample >> 3)
    } else {
        (0x80, sample >> 3)
    };
    let segment = (16 - (size as u16 >> 5).leading_zeros()).min(7) as i16;
    let step = size >> segment.max(1) & 15;
    (sign | (segment << 4 | step) as u8) ^ 0x55
}

/// Linear samples to µ-law.
pub fn to_ulaw(sample: i16) -> u8 {
    let sign = if sample < 0 { 0x80 } else { 0 };
    let size = (i32::from(sample).abs() + 0x84).min(0x7fff);
    // At least 0x84, so the highest bit is one of 7 to 14.
    let segment = (24 - size.leading_zeros() as i32).max(0);
    let step = size >> (segment + 3) & 15;
    !(sign | (segment << 4 | step) as u8)
}

/// Which end of a byte the first code of G.726 lies at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Packing {
    /// RFC 3551, 4.5.4.
    LowFirst,
    /// ITU-T I.366.2, named `AAL2-…` in RTP.
    HighFirst,
}

/// The decoder of ITU-T G.726 (12/90), step by step as its section 4 lists
/// them, with the recommendation's names beside ours.
pub(crate) struct Adpcm {
    bits: u32,
    /// The size of a step, followed quickly (`YU`) and slowly (`YL`).
    fast: i32,
    slow: i32,
    /// How large the codes were lately (`DMS`) and for longer (`DML`), and
    /// how quickly the step may follow (`AP`).
    lately: i32,
    longer: i32,
    speed: i32,
    /// The predictor: two coefficients on what was put together (`A`), six on
    /// the differences (`B`).
    a: [i32; 2],
    b: [i32; 6],
    /// The last two samples and the last six differences, as small floating
    /// point numbers.
    signals: [Float; 2],
    differences: [Float; 6],
    /// Signs of the last two sums (`PK`), and whether a tone is heard (`TD`).
    signs: [bool; 2],
    tone: bool,
}

/// One bit of sign, four of exponent, six of mantissa (4.2.6).
#[derive(Clone, Copy)]
struct Float {
    negative: bool,
    exponent: i32,
    mantissa: i32,
}

impl Float {
    const ZERO: Self = Self {
        negative: false,
        exponent: 0,
        mantissa: 32,
    };

    fn new(value: i32) -> Self {
        let size = value.abs() & 0x7fff;
        let exponent = 32 - size.leading_zeros() as i32;
        Self {
            negative: value < 0,
            exponent,
            mantissa: if size == 0 {
                32
            } else {
                (size << 6) >> exponent
            },
        }
    }

    /// `FMULT`.
    fn times(self, coefficient: i32) -> i32 {
        let factor = Self::new(coefficient >> 2);
        let exponent = self.exponent + factor.exponent;
        let product = ((self.mantissa * factor.mantissa + 48) >> 4) << 7;
        let size = if exponent <= 26 {
            product >> (26 - exponent)
        } else {
            (product << (exponent - 26)) & 0x7fff
        };
        if self.negative == factor.negative {
            size
        } else {
            -size
        }
    }
}

/// For each size of a code: the logarithm of the difference (`DQLN`), how the
/// step follows (`WI`) and how large the code counts (`FI`). The second half
/// of the codes mirrors the first (tables 7 to 10 and 4.2.4).
type Row = (i32, i32, i32);
const BITS_2: [Row; 2] = [(116, -22, 0), (365, 439, 7)];
const BITS_3: [Row; 4] = [(-2048, -4, 0), (135, 30, 1), (273, 137, 2), (373, 582, 7)];
const BITS_4: [Row; 8] = [
    (-2048, -12, 0),
    (4, 18, 0),
    (135, 41, 0),
    (213, 64, 1),
    (273, 112, 1),
    (323, 198, 1),
    (373, 355, 3),
    (425, 1122, 7),
];
const BITS_5: [Row; 16] = [
    (-2048, 14, 0),
    (-66, 14, 0),
    (28, 24, 0),
    (104, 39, 0),
    (169, 40, 0),
    (224, 41, 1),
    (274, 58, 1),
    (318, 100, 1),
    (358, 141, 1),
    (395, 179, 1),
    (429, 219, 2),
    (459, 280, 3),
    (488, 358, 4),
    (514, 440, 5),
    (539, 529, 6),
    (566, 696, 6),
];

impl Adpcm {
    /// Codes of `bits` bits, 2 to 5.
    pub(crate) fn new(bits: u32) -> Self {
        Self {
            bits,
            fast: 544,
            slow: 34_816,
            lately: 0,
            longer: 0,
            speed: 0,
            a: [0; 2],
            b: [0; 6],
            signals: [Float::ZERO; 2],
            differences: [Float::ZERO; 6],
            signs: [false; 2],
            tone: false,
        }
    }

    pub(crate) fn decode<'a>(
        &'a mut self,
        bytes: &'a [u8],
        packing: Packing,
    ) -> impl Iterator<Item = i16> + 'a {
        let bits = self.bits;
        let (mut held, mut count) = (0_u32, 0);
        let mut bytes = bytes.iter();
        std::iter::from_fn(move || {
            if count < bits {
                let byte = u32::from(*bytes.next()?);
                held = match packing {
                    Packing::LowFirst => held | byte << count,
                    Packing::HighFirst => held << 8 | byte,
                };
                count += 8;
            }
            count -= bits;
            let code = match packing {
                Packing::LowFirst => {
                    let code = held & ((1 << bits) - 1);
                    held >>= bits;
                    code
                }
                Packing::HighFirst => held >> count & ((1 << bits) - 1),
            };
            Some(self.sample(code))
        })
    }

    fn sample(&mut self, code: u32) -> i16 {
        let half = 1 << (self.bits - 1);
        let negative = code >= half;
        let row = if negative { 2 * half - 1 - code } else { code } as usize;
        let (logarithm, follow, large) = match self.bits {
            2 => BITS_2[row],
            3 => BITS_3[row],
            4 => BITS_4[row],
            _ => BITS_5[row],
        };

        // The step, between the quick and the slow one (`LIMA`, `MIX`).
        let share = (self.speed >> 2).min(64);
        let apart = self.fast - (self.slow >> 6);
        let part = (apart.abs() * share) >> 6;
        let step = (self.slow >> 6) + if apart < 0 { -part } else { part };

        // The difference this code stands for (`ADDA`, `ANTILOG`).
        let logarithm = logarithm + (step >> 2);
        let size = if logarithm < 0 {
            0
        } else {
            ((128 + (logarithm & 127)) << 7) >> (14 - (logarithm >> 7 & 15))
        };
        let difference = if negative { -size } else { size };

        // What was expected (`FMULT`, `ACCUM`), and what it is (`ADDB`).
        let sum = |floats: &[Float], factors: &[i32]| -> i32 {
            std::iter::zip(floats, factors)
                .map(|(float, &factor)| float.times(factor))
                .sum()
        };
        let sixes = sum(&self.differences, &self.b);
        let expected = i32::from((sixes + sum(&self.signals, &self.a)) as i16) >> 1;
        let sixes = i32::from(sixes as i16) >> 1;
        let signal = i32::from((expected + difference) as i16);

        self.adapt(difference, negative, sixes, signal, step, (follow, large));
        // 14 bits in the recommendation, 16 here.
        (signal * 4).clamp(-32_768, 32_767) as i16
    }

    fn adapt(
        &mut self,
        difference: i32,
        negative: bool,
        sixes: i32,
        signal: i32,
        step: i32,
        (follow, large): (i32, i32),
    ) {
        // A tone that jumps (`TRANS`).
        let whole = self.slow >> 15;
        let threshold = if whole > 9 {
            31 << 10
        } else {
            (32 + (self.slow >> 10 & 31)) << whole
        };
        let jump = self.tone && difference.abs() > (threshold + (threshold >> 1)) >> 1;

        // The step (`FUNCTW`, `FILTD`, `LIMB`, `FILTE`).
        self.fast = (step + ((follow * 32 - step) >> 5)).clamp(544, 5120);
        self.slow += self.fast + ((-self.slow) >> 6);

        // The predictor (`ADDC`, `XOR`, `UPA2`, `LIMC`, `UPA1`, `LIMD`, `UPB`).
        let sum = difference + sixes;
        let sign = sum < 0;
        let [first, second] = self.signs;
        self.signs = [sign, first];
        if jump {
            self.a = [0; 2];
            self.b = [0; 6];
        } else {
            let [a1, a2] = self.a;
            let turn = |differs: bool, value: i32| if differs { -value } else { value };
            let mut next = a2 - (a2 >> 7);
            if sum != 0 {
                let lean = 4 * a1.clamp(-8191, 8191);
                next += (turn(sign != second, 16_384) - turn(sign != first, lean)) >> 7;
            }
            let a2 = next.clamp(-12_288, 12_288);
            let up = if sum == 0 {
                0
            } else {
                turn(sign != first, 192)
            };
            let most = 15_360 - a2;
            self.a = [(a1 + up - (a1 >> 8)).clamp(-most, most), a2];
            let leak = if self.bits == 5 { 9 } else { 8 };
            for (factor, before) in std::iter::zip(&mut self.b, &self.differences) {
                let up = match difference {
                    0 => 0,
                    _ => turn(negative != before.negative, 128),
                };
                *factor += up - (*factor >> leak);
            }
        }
        self.tone = !jump && self.a[1] < -11_776;

        self.differences.rotate_right(1);
        // A difference of zero has a sign too: that of its code.
        self.differences[0] = Float {
            negative,
            ..Float::new(difference)
        };
        self.signals = [Float::new(signal), self.signals[0]];

        // How quickly the step may follow (`FILTA`, `FILTB`, `SUBTC`, `FILTC`,
        // `TRIGA`).
        self.lately += ((large << 9) - self.lately) >> 5;
        self.longer += ((large << 11) - self.longer) >> 7;
        let quick =
            step < 1536 || (4 * self.lately - self.longer).abs() >= self.longer >> 3 || self.tone;
        self.speed = if jump {
            256
        } else {
            self.speed + (((i32::from(quick) << 9) - self.speed) >> 4)
        };
    }
}

#[cfg(test)]
#[path = "sound_tests.rs"]
mod tests;
