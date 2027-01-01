//! Lenses, streams and stills, by the older media service and by the newer
//! one, in one set of words.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize};

use crate::address::Address;
use crate::answer::Answer;
use crate::ask::{Args, Request, Unasked, question};
use crate::call::Reached;
use crate::clock::truth;
use crate::failure::{Failure, Word};
use crate::op::{Op, Purpose, Service};
use crate::session::Device;
use crate::xml::Element;

/// From here on a device's limit of the bit rate is none: a camera answered
/// 2,147,483,647 kbit/s for "as much as it takes".
pub(crate) const NO_LIMIT_KBPS: u32 = 1_000_000;
/// The smallest width that is still a picture to look at on a wall. Below it
/// is what recorders show in a list.
const LIGHT_WIDTH: u32 = 352;

/// One lens of a camera, one channel of an encoder or a recorder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lens {
    /// From 1, in the order the device lists them.
    pub number: u32,
    /// The only name the standard gives a lens is the device's own mark.
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
}

pub(crate) fn lenses(answer: &Element) -> Vec<Lens> {
    let mut found: Vec<Lens> = Vec::new();
    for source in answer.each("VideoSources") {
        let Some(token) = source.attribute("token") else {
            continue;
        };
        found.push(Lens {
            number: found.len() as u32 + 1,
            name: token.to_owned(),
            width: number(source.said("Resolution/Width")),
            height: number(source.said("Resolution/Height")),
            fps: source.said("Framerate").and_then(real),
        });
    }
    found
}

/// A number a device wrote. `NaN` and `INF` are words of XML for a number and
/// say nothing about a picture.
pub(crate) fn real(text: &str) -> Option<f64> {
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

fn number(text: Option<&str>) -> Option<u32> {
    // `25.0` where the standard has a whole number.
    text?
        .parse::<f64>()
        .ok()
        .filter(|n| (0.0..=f64::from(u32::MAX)).contains(n))
        .map(|n| n.round() as u32)
}

/// How a picture is packed for one stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Encoder {
    pub token: String,
    /// `h264`, `h265`, `mjpeg`; another word is the device's own.
    pub codec: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f64>,
    /// `Some(None)` when the device sets no limit.
    #[serde(
        default,
        deserialize_with = "told",
        skip_serializing_if = "Option::is_none"
    )]
    pub kbps: Option<Option<u32>>,
    /// In the device's own steps; [`EncoderLimits`] says which.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<f64>,
    /// Pictures from one whole picture to the next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_every: Option<u32>,
    /// `cbr` or `vbr`; the older service cannot say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<String>,
    /// How many profiles use it. A change reaches all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_by: Option<u32>,
}

/// Keeps a `null` that was told apart from a field that is not there.
fn told<'de, D, T>(from: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(from).map(Some)
}

/// Our word for a codec.
pub(crate) fn codec(theirs: &str) -> String {
    match theirs.trim().to_ascii_uppercase().as_str() {
        "H264" | "H.264" => "h264".to_owned(),
        "H265" | "H.265" | "HEVC" => "h265".to_owned(),
        "JPEG" | "MJPEG" => "mjpeg".to_owned(),
        other => other.to_ascii_lowercase(),
    }
}

/// Reads an encoder's configuration, of either service: what one of them has
/// as an element the other has as an attribute.
pub(crate) fn encoder(config: &Element) -> Encoder {
    let rate = config.child("RateControl");
    let gov = config
        .attribute("GovLength")
        .or_else(|| config.said("H264/GovLength"))
        .or_else(|| config.said("H265/GovLength"))
        .or_else(|| config.said("MPEG4/GovLength"));
    Encoder {
        token: config.attribute("token").unwrap_or("").to_owned(),
        codec: codec(config.said("Encoding").unwrap_or("")),
        width: number(config.said("Resolution/Width")),
        height: number(config.said("Resolution/Height")),
        fps: rate
            .and_then(|rate| rate.said("FrameRateLimit"))
            .and_then(real),
        kbps: rate
            .and_then(|rate| number(rate.said("BitrateLimit")))
            .map(|kbps| (kbps < NO_LIMIT_KBPS).then_some(kbps)),
        quality: config.said("Quality").and_then(real),
        key_every: number(gov),
        rate: rate
            .and_then(|rate| rate.attribute("ConstantBitRate"))
            .and_then(truth)
            .map(|constant| if constant { "cbr" } else { "vbr" }.to_owned()),
        used_by: number(config.said("UseCount")),
    }
}

pub(crate) fn encoders(answer: &Element) -> Vec<Encoder> {
    answer.each("Configurations").map(encoder).collect()
}

/// One of the ways a device offers a lens: which picture, packed how, with
/// which motor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The lens it shows, by the device's own mark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lens: Option<String>,
    /// The mark of the picture's own settings (how it is turned, what is
    /// written on it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoder: Option<Encoder>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<String>,
    /// The mark of the motor's settings, where there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analytics: Option<String>,
}

pub(crate) fn profiles(answer: &Element) -> Vec<Profile> {
    answer
        .each("Profiles")
        .filter_map(|profile| {
            // The newer service has its parts one step further in and under
            // shorter names.
            let part = |old: &str, new: &str| {
                profile
                    .child(old)
                    .or_else(|| profile.at(&format!("Configurations/{new}")))
            };
            let mark = |part: Option<&Element>| {
                part.and_then(|part| part.attribute("token"))
                    .map(str::to_owned)
            };
            let picture = part("VideoSourceConfiguration", "VideoSource");
            Some(Profile {
                token: profile.attribute("token")?.to_owned(),
                name: profile.said("Name").map(str::to_owned),
                lens: picture
                    .and_then(|picture| picture.said("SourceToken"))
                    .map(str::to_owned),
                picture: mark(picture),
                encoder: part("VideoEncoderConfiguration", "VideoEncoder").map(encoder),
                sound: part("AudioEncoderConfiguration", "AudioEncoder")
                    .and_then(|sound| sound.said("Encoding"))
                    .map(str::to_ascii_lowercase),
                dome: mark(part("PTZConfiguration", "PTZ")),
                analytics: mark(part("VideoAnalyticsConfiguration", "Analytics")),
            })
        })
        .collect()
}

/// Which of a lens's streams is which.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Streams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub third: Option<Profile>,
    /// `true` when the device did not say how large every picture is, and the
    /// order it lists them in was believed instead: the older service has no
    /// word for H.265 and leaves such a stream without one.
    pub unsure: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    Main,
    Light,
    Third,
}

impl Streams {
    pub fn get(&self, which: Which) -> Option<&Profile> {
        match which {
            Which::Main => self.main.as_ref(),
            Which::Light => self.light.as_ref(),
            Which::Third => self.third.as_ref(),
        }
    }
}

/// Sorts the profiles of one lens into its streams: the largest picture is the
/// main one, the smallest that is still a picture the light one.
///
/// Two profiles with the same encoder are one stream. JPEG counts only where
/// there is nothing else: it is there for stills and old browsers.
pub fn streams(profiles: &[Profile], lens: &str) -> Streams {
    let mut encoders: HashSet<&str> = HashSet::new();
    let mut own: Vec<&Profile> = profiles
        .iter()
        // Without a word about the lens it can only be the one there is.
        .filter(|profile| profile.lens.as_deref().is_none_or(|known| known == lens))
        // One for the metadata or the sound alone has no picture to be large
        // or small.
        .filter(|profile| {
            profile.encoder.is_some() || profile.lens.is_some() || profile.picture.is_some()
        })
        .filter(|profile| match &profile.encoder {
            Some(encoder) => encoders.insert(&encoder.token),
            None => true,
        })
        .collect();
    let is_jpeg = |profile: &&Profile| {
        profile
            .encoder
            .as_ref()
            .is_some_and(|encoder| encoder.codec == "mjpeg")
    };
    if !own.iter().all(is_jpeg) {
        own.retain(|profile| !is_jpeg(profile));
    }
    let size = |profile: &Profile| -> Option<(u32, u32)> {
        let encoder = profile.encoder.as_ref()?;
        Some((encoder.width?, encoder.height?))
    };
    let area = |profile: &Profile| size(profile).map(|(w, h)| u64::from(w) * u64::from(h));
    let unsure = own.iter().any(|profile| size(profile).is_none());
    if !unsure {
        // The device's order stays between two of one size.
        own.sort_by_key(|profile| std::cmp::Reverse(area(profile)));
    }
    let mut rest = own.into_iter().cloned().collect::<Vec<_>>();
    let take = |rest: &mut Vec<Profile>, at: usize| (at < rest.len()).then(|| rest.remove(at));
    let main = take(&mut rest, 0);
    let light = if unsure {
        take(&mut rest, 0)
    } else {
        let wide = |profile: &Profile| size(profile).is_some_and(|(w, _)| w >= LIGHT_WIDTH);
        // The last one that is wide enough; else the largest of the small.
        let at = rest.iter().rposition(wide).unwrap_or(0);
        take(&mut rest, at)
    };
    let third = take(&mut rest, 0);
    Streams {
        main,
        light,
        third,
        unsure,
    }
}

/// What an encoder takes, for each codec it has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EncoderLimits {
    pub codecs: Vec<CodecLimits>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CodecLimits {
    pub codec: String,
    /// Width and height, as they belong together.
    pub sizes: Vec<(u32, u32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kbps: Option<Span>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_every: Option<Span>,
    /// In the device's own steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<Span>,
    /// The codec's own profiles, `Main`, `High`, simplest first as listed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profiles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constant_rate: Option<bool>,
}

/// From where to where a value may go.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Span {
    pub min: f64,
    pub max: f64,
    /// The only values in it, when the device named them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<f64>,
}

impl Span {
    pub fn holds(&self, value: f64) -> bool {
        const NEAR: f64 = 1e-6;
        if self.only.is_empty() {
            (self.min - NEAR..=self.max + NEAR).contains(&value)
        } else {
            self.only.iter().any(|known| (known - value).abs() < NEAR)
        }
    }

    /// What may be chosen, for a person.
    pub(crate) fn says(&self) -> String {
        if self.only.is_empty() {
            format!("{} to {}", self.min, self.max)
        } else {
            let all: Vec<String> = self.only.iter().map(f64::to_string).collect();
            all.join(", ")
        }
    }
}

/// `<XRange><Min>1</Min><Max>25</Max></XRange>`. A range that ends before it
/// begins says nothing.
pub(crate) fn span(element: Option<&Element>) -> Option<Span> {
    let part = |name: &str| real(element?.said(name)?);
    let (min, max) = (part("Min")?, part("Max")?);
    (min.is_finite() && max.is_finite() && min <= max).then(|| Span {
        min,
        max,
        only: Vec::new(),
    })
}

/// `"25 20 15"`, an attribute of the newer service.
fn listed(text: Option<&str>) -> Option<Span> {
    let mut all: Vec<f64> = text?
        .split([' ', ','])
        .filter_map(|part| part.parse().ok())
        .filter(|n: &f64| n.is_finite())
        .collect();
    all.sort_by(f64::total_cmp);
    all.dedup();
    Some(Span {
        min: *all.first()?,
        max: *all.last()?,
        only: all,
    })
}

fn sizes(codec: &Element) -> Vec<(u32, u32)> {
    codec
        .each("ResolutionsAvailable")
        .filter_map(|size| Some((number(size.said("Width"))?, number(size.said("Height"))?)))
        .collect()
}

/// Reads what an encoder takes, of either service.
pub(crate) fn encoder_limits(answer: &Element) -> EncoderLimits {
    let mut codecs = Vec::new();
    for options in answer.each("Options") {
        if let Some(theirs) = options.said("Encoding") {
            // The newer service has one entry for each codec.
            let gov = listed(options.attribute("GovLengthRange")).map(|span| Span {
                only: Vec::new(),
                ..span
            });
            codecs.push(CodecLimits {
                codec: codec(theirs),
                sizes: sizes(options),
                fps: listed(options.attribute("FrameRatesSupported")),
                kbps: span(options.child("BitrateRange")),
                key_every: gov,
                quality: span(options.child("QualityRange")),
                profiles: words(options.attribute("ProfilesSupported")),
                constant_rate: options
                    .attribute("ConstantBitRateSupported")
                    .and_then(truth),
            });
            continue;
        }
        // The older one has one entry with an element for each codec, and the
        // bit rate in an extension that came later.
        for (name, ours) in [("H264", "h264"), ("MPEG4", "mpeg4"), ("JPEG", "mjpeg")] {
            let extended = options.at(&format!("Extension/{name}"));
            let Some(limits) = options.child(name).or(extended) else {
                continue;
            };
            codecs.push(CodecLimits {
                codec: ours.to_owned(),
                sizes: sizes(limits),
                fps: span(limits.child("FrameRateRange")),
                kbps: span(extended.and_then(|more| more.child("BitrateRange"))),
                key_every: span(limits.child("GovLengthRange")),
                quality: span(options.child("QualityRange")),
                profiles: limits
                    .each("H264ProfilesSupported")
                    .map(|profile| profile.text().to_owned())
                    .collect(),
                constant_rate: None,
            });
        }
    }
    EncoderLimits { codecs }
}

fn words(text: Option<&str>) -> Vec<String> {
    text.unwrap_or("")
        .split([' ', ','])
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// An address the device gave for a stream or a still, made one that leads to
/// the device as it was reached.
///
/// Its host is not used but compared: a device behind a forwarded port names
/// the address it has inside. Whoever opens it signs in with the login it has;
/// one that stood in the address was left out.
pub(crate) fn own(address: Address, reached: &Reached) -> Result<Address, Failure> {
    if !address.is_own(reached) {
        return Err(Failure::Elsewhere(address.elsewhere(reached)));
    }
    Ok(address.on(address.scheme(), &reached.host, address.port()))
}

/// The address in the answer to `GetStreamUri` and its like: the newer service
/// gives it bare, the older ones wrapped, and some the other way round.
pub(crate) fn address(answer: &Answer) -> Option<Address> {
    answer
        .address("Uri")
        .or_else(|| answer.address("MediaUri/Uri"))
}

impl Device {
    /// The lenses, numbered from 1.
    pub async fn lenses(&self) -> Result<Vec<Lens>, Failure> {
        let answer = self
            .answer(Op::GetVideoSources, Args::none(), Purpose::Read)
            .await?;
        Ok(lenses(&answer))
    }

    /// The profiles, by the newer media service where the device has it.
    pub async fn profiles(&self) -> Result<Vec<Profile>, Failure> {
        let (_, answer) = self.media(Op::GetProfiles2, Args::none()).await?;
        Ok(profiles(&answer))
    }

    /// Where one stream is fetched. It leads to this device and holds no
    /// login, or, where the device put one into the path, says that it is a
    /// secret.
    pub async fn stream_address(&self, profile: &Profile) -> Result<Address, Failure> {
        self.address_of(Op::GetStreamUri2, profile).await
    }

    /// Where a still is fetched. It is asked for with the same login.
    pub async fn still_address(&self, profile: &Profile) -> Result<Address, Failure> {
        self.address_of(Op::GetSnapshotUri2, profile).await
    }

    /// Asks for a whole picture now, on every stream of a profile, so that
    /// whoever begins to watch does not wait for the next one.
    pub async fn key_picture(&self, profile: &str) -> Result<Request, Failure> {
        let op = if self.has(Service::Media2).await? {
            Op::SetSynchronizationPoint2
        } else {
            Op::SetSynchronizationPoint
        };
        let args = Args::none().with("profile", profile);
        Ok(question(op, &args, Purpose::Use, None)?)
    }

    async fn address_of(&self, op: Op, profile: &Profile) -> Result<Address, Failure> {
        let args = Args::none().with("profile", profile.token.as_str());
        let (_, answer) = self.media(op, args).await?;
        let address = address(&answer).ok_or_else(|| {
            Failure::Fault(crate::Fault::broken("it names no address that can be read"))
        })?;
        own(address, &self.call().reached())
    }

    /// Asks a question of the newer media service, and the same of the older
    /// one where the newer does not have it, answers it with rubbish, or has
    /// nothing in it. Never after a clear no and never after silence. Says
    /// which of the two answered: what is read from one is written to that one.
    ///
    /// For questions only. A change that went unanswered is never sent by the
    /// other service.
    pub(crate) async fn media(&self, op: Op, args: Args) -> Result<(Op, Answer), Failure> {
        let has_older = self.has(Service::Media).await?;
        let older = op.twin().filter(|_| has_older);
        if !self.has(Service::Media2).await? {
            let Some(older) = older else {
                let twin = op.twin().map_or(op.service(), Op::service);
                return Err(match self.lacks(op.service()) {
                    Failure::NoService(_) => self.lacks(twin),
                    elsewhere => elsewhere,
                });
            };
            let answer = self.answer(older, args, Purpose::Read).await?;
            return Ok((older, answer));
        }
        let newer = self.answer(op, args.clone(), Purpose::Read).await;
        let nothing = match &newer {
            Ok(answer) => answer.is_bare(),
            Err(failure) => matches!(failure.word(), Word::NotSupported | Word::Broken),
        };
        if let Some(older) = older.filter(|_| nothing) {
            let answer = self.answer(older, args, Purpose::Read).await;
            // An empty list from both is an empty list, and it is the newer
            // service that will be asked to put something in it.
            if answer.as_ref().is_ok_and(|answer| !answer.is_bare()) || newer.is_err() {
                return answer.map(|answer| (older, answer));
            }
        }
        newer.map(|answer| (op, answer))
    }
}

/// The lens of this number.
pub(crate) fn lens(all: &[Lens], number: u32) -> Result<&Lens, Unasked> {
    all.iter()
        .find(|lens| lens.number == number)
        .ok_or_else(|| {
            Unasked::refused(
                format!("channel {number}"),
                match all.len() {
                    0 => "this device names no lens".to_owned(),
                    1 => "this device has one".to_owned(),
                    n => format!("this device has {n}"),
                },
            )
        })
}
