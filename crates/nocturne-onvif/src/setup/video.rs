//! How a stream is packed: size, rate, codec.
//!
//! Which stream is the main one is worked out from the profiles, as it is for
//! watching, so that the setting and the picture mean the same stream.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{
    Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, beside, change, choices,
    from_percent, number, percent, span,
};
use crate::ask::{Args, Request, Unasked, decimal};
use crate::failure::Failure;
use crate::fault::Fault;
use crate::media::{
    CodecLimits, Encoder, EncoderLimits, NO_LIMIT_KBPS, Span, Which, encoder, encoder_limits,
    streams,
};
use crate::ns;
use crate::op::{Op, Service};
use crate::xml::Element;

pub(super) struct Stream(pub(super) Which);

struct Told {
    key: Key,
    told_by: Op,
    config: Element,
    limits: EncoderLimits,
    unsure: bool,
    /// How many of the device's ways to watch have this encoder.
    used_by: usize,
}

impl Stream {
    async fn load(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Told, Failure> {
        let lens = sheet.lens(to.channel).await?.name;
        let profiles = sheet.profiles().await?;
        let streams = streams(&profiles, &lens);
        let token = streams
            .get(self.0)
            .and_then(|profile| profile.encoder.as_ref())
            .map(|encoder| encoder.token.clone())
            .ok_or_else(|| {
                Failure::Unasked(Unasked::refused(
                    format!("channel {}", to.channel),
                    match self.0 {
                        Which::Main => "the device lists no stream whose settings it tells",
                        _ => "the device lists no such stream",
                    },
                ))
            })?;
        let answer = sheet
            .ask(Op::GetVideoEncoderConfigurations2, Args::none())
            .await?;
        let config = answer
            .1
            .each("Configurations")
            .find(|config| config.attribute("token") == Some(&token))
            .cloned()
            .ok_or_else(|| {
                Failure::Fault(Fault::broken(format!(
                    "\"{token}\" is not on its list of encoders"
                )))
            })?;
        let key = Key::Encoder(token.clone());
        sheet.keep(key.clone(), answer.0, Some(config));
        // Of the same service: the older one has no word for the newer codec,
        // and what is offered there is what can be written there.
        let options = sheet
            .options(
                beside(answer.0, Op::GetVideoEncoderConfigurationOptions2),
                Args::none().with("configuration", token.as_str()),
            )
            .await?;
        let used_by = profiles
            .iter()
            .filter(|profile| profile.encoder.as_ref().is_some_and(|e| e.token == token))
            .count();
        Ok(Told {
            config: sheet.is(&key)?.clone(),
            limits: options
                .map(|answer| encoder_limits(&answer.1))
                .unwrap_or_default(),
            unsure: streams.unsure,
            told_by: answer.0,
            used_by,
            key,
        })
    }
}

impl Told {
    fn limits_of(&self, codec: &str) -> Option<&CodecLimits> {
        self.limits
            .codecs
            .iter()
            .find(|limits| limits.codec == codec)
    }
}

fn found(told: &Told) -> Found {
    let is: Encoder = encoder(&told.config);
    let limits = told.limits_of(&is.codec);
    let mut found = Found::default();
    found.tell_if("codec", (!is.codec.is_empty()).then_some(is.codec.as_str()));
    found.tell_if("width", is.width);
    found.tell_if("height", is.height);
    found.tell_if("fps", is.fps.map(number));
    found.tell_if("kbps", is.kbps);
    found.tell_if("rate", is.rate.as_deref());
    if let Some(quality) = is.quality {
        let range = limits.and_then(|limits| limits.quality.as_ref());
        match range.and_then(|range| percent(quality, range.min, range.max)) {
            Some(percent) => found.tell("quality", percent),
            None => found.note(format!(
                "It says {} for the quality, and not out of how much.",
                decimal(quality)
            )),
        }
    }
    found.tell_if("key_every", is.key_every);
    if is.kbps == Some(None) {
        found.note("It sets no limit to the bit rate.");
    }
    let every = told
        .config
        .said("RateControl/EncodingInterval")
        .and_then(|every| every.parse::<u32>().ok());
    if let Some(every) = every.filter(|every| *every > 1) {
        found.note(format!("Of the pictures it takes it sends one in {every}."));
    }
    if told.unsure {
        found.note(
            "It does not say how large every picture is, so which stream is which was taken \
             from the order of its list.",
        );
    }
    found
}

/// A list of sizes as a person says them.
fn sizes(all: &[(u32, u32)]) -> String {
    let all: Vec<String> = all.iter().map(|(w, h)| format!("{w}x{h}")).collect();
    all.join(", ")
}

#[async_trait]
impl Property for Stream {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(found(&self.load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = self.load(sheet, to).await?;
        let mut limits = Fields::new();
        let codecs = told
            .limits
            .codecs
            .iter()
            .map(|limits| limits.codec.as_str());
        limits.insert("codec".to_owned(), choices(codecs));
        // Each codec has its own, so they stand under its name.
        let each: Fields = told
            .limits
            .codecs
            .iter()
            .map(|limits| (limits.codec.clone(), of_codec(limits)))
            .collect();
        limits.insert("by_codec".to_owned(), Value::Object(each));
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = self.load(sheet, to).await?;
        want.only_told(&found(&told))?;
        let is = encoder(&told.config);
        let mut done = Done::default();

        let offered: Vec<&str> = told
            .limits
            .codecs
            .iter()
            .map(|l| l.codec.as_str())
            .collect();
        // What it is already may always be asked for.
        let codec = match want.text("codec")? {
            Some(codec) if codec == is.codec => codec,
            Some(_) => want.word("codec", &offered)?.unwrap_or(&is.codec),
            None => &is.codec,
        };
        let other_codec = codec != is.codec;
        let none = CodecLimits::default();
        let limits = told.limits_of(codec).unwrap_or(&none);
        let config = sheet.is(&told.key)?;
        if other_codec {
            set_codec(config, told.told_by, codec, limits, &mut done);
        }

        // ---------------------------------------------------------- the size
        let whole = |field: &str| want.whole(field, 1, 100_000).map(|n| n.map(|n| n as u32));
        let (width, height) = (whole("width")?, whole("height")?);
        let size = (width.or(is.width), height.or(is.height));
        if let (Some(width), Some(height)) = size {
            let same = (is.width, is.height) == size;
            // One the device listed, and never one it bends to its own taste.
            if (!same || other_codec)
                && !limits.sizes.is_empty()
                && !limits.sizes.contains(&(width, height))
            {
                return Err(want
                    .refuse(
                        "width",
                        format!("{width}x{height} is not offered: {}", sizes(&limits.sizes)),
                    )
                    .into());
            }
            if !same {
                set(config, "Resolution/Width", &width.to_string());
                set(config, "Resolution/Height", &height.to_string());
            }
        }

        // --------------------------------------------------- the other numbers
        let fits = |field: &str, value: f64, span: Option<&Span>| match span {
            Some(span) if !span.holds(value) => Err(want.refuse(
                field,
                format!("{} is not offered: {}", decimal(value), span.says()),
            )),
            _ => Ok(()),
        };
        if let Some(fps) = want.number("fps", 0.01, 1000.0)? {
            // What it has already may be wanted, whatever its list says.
            if other_codec || is.fps != Some(fps) {
                fits("fps", fps, limits.fps.as_ref())?;
            }
            if fps.fract() != 0.0 && told.told_by.service() != Service::Media2 {
                return Err(want
                    .refuse("fps", "must be a whole number for the older media service")
                    .into());
            }
            if is.fps != Some(fps) {
                set(config, "RateControl/FrameRateLimit", &decimal(fps));
            }
        } else if let Some(fps) = is.fps.filter(|_| other_codec) {
            fits("fps", fps, limits.fps.as_ref())?;
        }
        // A codec that does not take what the old one had: said here, where a
        // number can still be given, and not by the camera.
        if other_codec {
            if let Some(kbps) = is.kbps.flatten().filter(|_| !want.has("kbps")) {
                fits("kbps", kbps.into(), limits.kbps.as_ref())?;
            }
            if let Some(every) = is.key_every.filter(|_| !want.has("key_every")) {
                fits("key_every", every.into(), limits.key_every.as_ref())?;
            }
        }
        if want.has("kbps") {
            let kbps = match want.is_null("kbps") {
                false => want
                    .whole("kbps", 1, NO_LIMIT_KBPS.into())?
                    .map(|n| n as f64),
                // "None" is a number too: the largest it takes, if that is one
                // that means none.
                true if is.kbps == Some(None) => None,
                true => {
                    let most = limits.kbps.as_ref().map(|span| span.max);
                    let none = most.filter(|most| *most >= f64::from(NO_LIMIT_KBPS));
                    Some(none.ok_or_else(|| {
                        want.refuse("kbps", "needs a number: this device always has a limit")
                    })?)
                }
            };
            if let Some(kbps) = kbps {
                let same = is.kbps == Some(Some(kbps as u32));
                if other_codec || !same {
                    fits("kbps", kbps, limits.kbps.as_ref())?;
                }
                if !same {
                    set(config, "RateControl/BitrateLimit", &decimal(kbps));
                }
            }
        }
        if let Some(rate) = want.word("rate", &["cbr", "vbr"])? {
            if rate == "cbr"
                && is.rate.as_deref() != Some("cbr")
                && limits.constant_rate == Some(false)
            {
                return Err(want
                    .refuse("rate", "cannot be held constant by this device")
                    .into());
            }
            if let Some(control) = config.child_mut("RateControl")
                && is.rate.as_deref() != Some(rate)
            {
                control.set_attribute("ConstantBitRate", (rate == "cbr").to_string());
            }
        }
        if let Some(quality) = want.number("quality", 0.0, 100.0)?
            && let Some(range) = &limits.quality
        {
            let before = config.said("Quality").unwrap_or("").to_owned();
            let was = before.parse().ok();
            if was.and_then(|was| percent(was, range.min, range.max))
                != Some(quality.round() as i64)
            {
                let text = from_percent(quality, range.min, range.max, &before);
                set(config, "Quality", &text);
            }
        }
        if let Some(every) = want.whole("key_every", 1, 100_000)? {
            let same = is.key_every == u32::try_from(every).ok();
            if other_codec || !same {
                fits("key_every", every as f64, limits.key_every.as_ref())?;
            }
            if !same {
                set_key_every(config, &every.to_string());
            }
        }

        if *config == told.config {
            return Ok(Done::default());
        }
        done.notes.push(
            "The picture breaks off for some seconds, for everybody who watches and for the \
             recorder."
                .to_owned(),
        );
        if told.used_by > 1 {
            done.notes.push(format!(
                "{} of the camera's profiles use this stream: it changes for all of them.",
                told.used_by
            ));
        }
        Ok(done)
    }
}

fn set(config: &mut Element, at: &str, text: &str) {
    if let Some(place) = config.at_mut(at) {
        place.set_text(text);
    }
}

fn set_key_every(config: &mut Element, every: &str) {
    if config.attribute("GovLength").is_some() {
        config.set_attribute("GovLength", every);
        return;
    }
    for codec in ["H264", "H265", "MPEG4"] {
        set(config, &format!("{codec}/GovLength"), every);
    }
}

/// Another codec takes one of its own profiles with it: what the old one had
/// means nothing to it.
fn set_codec(
    config: &mut Element,
    told_by: Op,
    codec: &str,
    limits: &CodecLimits,
    done: &mut Done,
) {
    let theirs = match codec {
        "h264" => "H264",
        "h265" => "H265",
        "mjpeg" => "JPEG",
        "mpeg4" => "MPEG4",
        other => other,
    };
    set(config, "Encoding", theirs);
    let profile = ["Main", "High", "Main10", "Baseline"]
        .iter()
        .find(|known| limits.profiles.iter().any(|offered| offered == *known))
        .map(|known| (*known).to_owned())
        .or_else(|| limits.profiles.first().cloned());
    if told_by.service() == Service::Media2 {
        match &profile {
            Some(profile) => config.set_attribute("Profile", profile.as_str()),
            None => config.remove_attribute("Profile"),
        }
    } else {
        // The older service has an element for each codec, and only the one in
        // use may stand there.
        let every = config
            .said("H264/GovLength")
            .or_else(|| config.said("H265/GovLength"))
            .or_else(|| config.said("MPEG4/GovLength"))
            .map(str::to_owned);
        config.remove("H264");
        config.remove("H265");
        config.remove("MPEG4");
        if matches!(theirs, "H264" | "MPEG4") {
            let least = limits
                .key_every
                .as_ref()
                .map_or(50.0, |span| 50f64.clamp(span.min, span.max));
            let part = |name: &str, text: String| Element::new(ns::TT, name).with_text(text);
            let mut own = Element::new(ns::TT, theirs)
                .with(part("GovLength", every.unwrap_or_else(|| decimal(least))));
            own.push(part(
                &format!("{}Profile", if theirs == "H264" { "H264" } else { "Mpeg4" }),
                profile.clone().unwrap_or_else(|| "Main".to_owned()),
            ));
            config.insert_before(&["Multicast", "SessionTimeout"], own);
        }
    }
    done.notes.push(match profile {
        Some(profile) => format!(
            "Packed as {theirs} with its profile \"{profile}\". Older recorders and browsers may \
             not show it."
        ),
        None => format!("Packed as {theirs}. Older recorders and browsers may not show it."),
    });
}

/// What one codec offers, field by field.
fn of_codec(limits: &CodecLimits) -> Value {
    let of = |range: &Option<Span>| match range {
        Some(range) if !range.only.is_empty() => choices(range.only.iter().copied().map(number)),
        Some(range) => span(range.min, range.max),
        None => Value::Null,
    };
    json!({
        "sizes": limits.sizes,
        "fps": of(&limits.fps),
        "kbps": of(&limits.kbps),
        "key_every": of(&limits.key_every),
        "quality": limits.quality.is_some().then(|| span(0.0, 100.0)),
        "rate": match limits.constant_rate {
            Some(true) => choices(["cbr", "vbr"]),
            Some(false) => choices(["vbr"]),
            None => Value::Null,
        },
    })
}

pub(super) fn request(thing: &Thing) -> Result<Request, Unasked> {
    change(
        beside(thing.told_by, Op::SetVideoEncoderConfiguration2),
        Args::none().wholes("configuration", &thing.is),
    )
}
