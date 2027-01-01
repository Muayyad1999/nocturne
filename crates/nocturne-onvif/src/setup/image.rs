//! How the picture looks: one object for each lens, whatever of it changes.
//!
//! Every number in it is on a scale of the device's own, which another question
//! tells. A number without its scale is not told: 128 may be the middle or the
//! end.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{
    Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, change, choices, from_percent,
    number, percent, span,
};
use crate::ask::{Args, Request, Unasked, decimal, lasting};
use crate::clock::read_lasting;
use crate::failure::Failure;
use crate::fault::Fault;
use crate::media::{Span, real, span as range};
use crate::op::Op;
use crate::xml::Element;

/// The settings of one lens as the sheet has them, and what may be chosen.
struct Told {
    key: Key,
    settings: Element,
    /// Empty when the device does not say.
    options: Element,
}

async fn load(sheet: &mut Sheet<'_>, to: &Target) -> Result<Told, Failure> {
    let lens = sheet.lens(to.channel).await?.name;
    let args = || Args::none().with("source", lens.as_str());
    let answer = sheet.ask(Op::GetImagingSettings, args()).await?;
    let told = answer.1.child("ImagingSettings").cloned().ok_or_else(|| {
        Failure::Fault(Fault::broken("it answered without the settings themselves"))
    })?;
    let key = Key::Imaging(lens.clone());
    sheet.keep(key.clone(), Op::GetImagingSettings, Some(told));
    let options = sheet.options(Op::GetImagingOptions, args()).await?;
    let options = options.and_then(|answer| answer.1.child("ImagingOptions").cloned());
    Ok(Told {
        settings: sheet.is(&key)?.clone(),
        options: options.unwrap_or_else(|| Element::new("", "ImagingOptions")),
        key,
    })
}

pub(super) fn request(lens: &str, thing: &Thing) -> Result<Request, Unasked> {
    change(
        Op::SetImagingSettings,
        Args::none()
            .with("source", lens)
            .wholes("settings", &thing.is),
    )
}

impl Told {
    fn number(&self, at: &str) -> Option<f64> {
        real(self.settings.said(at)?)
    }

    fn range(&self, at: &str) -> Option<Span> {
        range(self.options.at(at))
    }

    /// A number of the device on our scale.
    fn tell_scaled(&self, found: &mut Found, field: &str, at: &str, range: Option<Span>) {
        let Some(value) = self.number(at) else {
            return;
        };
        match range.and_then(|range| percent(value, range.min, range.max)) {
            Some(percent) => found.tell(field, percent),
            None => found.note(format!(
                "It says {} for {field}, and not out of how much.",
                decimal(value)
            )),
        }
    }

    /// Words of the device for a mode, `ON`, `AUTO`, as [`Told::may`] lists
    /// them, or all of them where it lists none.
    fn may(&self, at: &str) -> Option<Vec<String>> {
        let (above, name) = at.rsplit_once('/').unwrap_or(("", at));
        let list = match above {
            "" => Some(&self.options),
            above => self.options.at(above),
        };
        let words: Vec<String> = list?
            .each(name)
            .map(|word| word.text().to_ascii_uppercase())
            .collect();
        (!words.is_empty()).then_some(words)
    }
}

/// Writes our 0 to 100 on the device's scale. The device's own text stays when
/// it says the same already.
fn set_scaled(
    settings: &mut Element,
    want: &Want<'_>,
    field: &str,
    at: &str,
    range: Option<Span>,
) -> Result<(), Unasked> {
    let Some(wanted) = want.number(field, 0.0, 100.0)? else {
        return Ok(());
    };
    let (Some(range), Some(place)) = (range, settings.at_mut(at)) else {
        return Ok(());
    };
    let before = place.text().to_owned();
    let is = before.parse().ok();
    if is.and_then(|is| percent(is, range.min, range.max)) != Some(wanted.round() as i64) {
        place.set_text(from_percent(wanted, range.min, range.max, &before));
    }
    Ok(())
}

fn set_word(settings: &mut Element, at: &str, word: &str) {
    if let Some(place) = settings.at_mut(at)
        && !place.text().eq_ignore_ascii_case(word)
    {
        place.set_text(word);
    }
}

fn scale() -> Value {
    span(0.0, 100.0)
}

// ------------------------------------------------------- light and colour, edges

/// Our field, and where both the number and its scale stand.
type Numbers = &'static [(&'static str, &'static str)];

const LOOK: Numbers = &[
    ("brightness", "Brightness"),
    ("contrast", "Contrast"),
    ("saturation", "ColorSaturation"),
];

pub(super) struct Look;

fn look(told: &Told) -> Found {
    let mut found = Found::default();
    for (field, at) in LOOK {
        told.tell_scaled(&mut found, field, at, told.range(at));
    }
    found
}

#[async_trait]
impl Property for Look {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(look(&load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let found = self.read(sheet, to).await?;
        Ok(found.values.keys().map(|k| (k.clone(), scale())).collect())
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        want.only_told(&look(&told))?;
        let is = sheet.is(&told.key)?;
        for (field, at) in LOOK {
            set_scaled(is, want, field, at, told.range(at))?;
        }
        Ok(Done::default())
    }
}

pub(super) struct Sharp;

const NOISE: &str = "Extension/Extension/Extension/NoiseReduction/Level";

/// The standard lays this one number from 0 to 1 itself.
fn noise() -> Option<Span> {
    Some(Span {
        min: 0.0,
        max: 1.0,
        only: Vec::new(),
    })
}

fn sharp(told: &Told) -> Found {
    let mut found = Found::default();
    told.tell_scaled(
        &mut found,
        "sharpness",
        "Sharpness",
        told.range("Sharpness"),
    );
    told.tell_scaled(&mut found, "noise", NOISE, noise());
    found
}

#[async_trait]
impl Property for Sharp {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(sharp(&load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let found = self.read(sheet, to).await?;
        Ok(found.values.keys().map(|k| (k.clone(), scale())).collect())
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        want.only_told(&sharp(&told))?;
        let is = sheet.is(&told.key)?;
        set_scaled(is, want, "sharpness", "Sharpness", told.range("Sharpness"))?;
        set_scaled(is, want, "noise", NOISE, noise())?;
        Ok(Done::default())
    }
}

// --------------------------------------------------------------- against the light

pub(super) struct Backlight;

/// Two switches of the standard for one choice of ours. The wide range stands
/// first: a device that has both on uses it.
const AGAINST: [(&str, &str); 2] = [
    ("wdr", "WideDynamicRange"),
    ("blc", "BacklightCompensation"),
];

fn against(told: &Told) -> Option<&'static str> {
    let has = AGAINST
        .iter()
        .any(|(_, at)| told.settings.said(&format!("{at}/Mode")).is_some());
    let on = AGAINST.iter().find(|(_, at)| {
        told.settings
            .said(&format!("{at}/Mode"))
            .is_some_and(|mode| mode.eq_ignore_ascii_case("ON"))
    });
    on.map(|(ours, _)| *ours).or(has.then_some("none"))
}

fn backlight(told: &Told) -> Found {
    let mut found = Found::default();
    let mode = against(told);
    found.tell_if("mode", mode);
    let on = AGAINST.iter().find(|(ours, _)| Some(*ours) == mode);
    match on {
        Some((_, at)) => {
            let at = format!("{at}/Level");
            told.tell_scaled(&mut found, "level", &at, told.range(&at));
        }
        // Nothing is on, so there is nothing to be strong or weak.
        None if mode.is_some() => found.tell("level", Value::Null),
        None => {}
    }
    found
}

fn backlight_modes(told: &Told) -> Vec<&'static str> {
    let may = |at: &str| {
        told.settings.said(&format!("{at}/Mode")).is_some()
            && told
                .may(&format!("{at}/Mode"))
                .is_none_or(|modes| modes.iter().any(|mode| mode == "ON"))
    };
    std::iter::once("none")
        .chain(
            AGAINST
                .iter()
                .filter(|(_, at)| may(at))
                .map(|(ours, _)| *ours),
        )
        .collect()
}

#[async_trait]
impl Property for Backlight {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(backlight(&load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let mut limits = Fields::new();
        if against(&told).is_some() {
            limits.insert("mode".to_owned(), choices(backlight_modes(&told)));
            let mut scaled = AGAINST
                .iter()
                .map(|(_, at)| told.range(&format!("{at}/Level")));
            if scaled.any(|range| range.is_some()) {
                limits.insert("level".to_owned(), scale());
            }
        }
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        let Some(before) = against(&told) else {
            return Err(want
                .refuse(
                    "mode",
                    "is not told by this device, so it cannot be changed",
                )
                .into());
        };
        let mode = want
            .word("mode", &backlight_modes(&told))?
            .unwrap_or(before);
        let is = sheet.is(&told.key)?;
        // Whoever asks for another strength did not ask for the other switch to
        // be turned, which may be on beside it.
        if mode != before {
            for (ours, at) in AGAINST {
                set_word(
                    is,
                    &format!("{at}/Mode"),
                    if ours == mode { "ON" } else { "OFF" },
                );
            }
        }
        if want.has("level") && !want.is_null("level") {
            let at = AGAINST
                .iter()
                .find(|(ours, _)| *ours == mode)
                .map(|(_, at)| format!("{at}/Level"))
                .ok_or_else(|| want.refuse("level", "means nothing while it is off"))?;
            let range = told.range(&at);
            if range.is_none() || told.number(&at).is_none() {
                return Err(want
                    .refuse("level", format!("cannot be chosen for \"{mode}\" here"))
                    .into());
            }
            set_scaled(is, want, "level", &at, range)?;
        }
        Ok(Done::default())
    }
}

// --------------------------------------------------------------------- exposure

pub(super) struct Exposure;

/// Microseconds there, milliseconds here.
const TIMES: Numbers = &[
    ("shortest_ms", "Exposure/MinExposureTime"),
    ("longest_ms", "Exposure/MaxExposureTime"),
];
const MODES: [(&str, &str); 2] = [("auto", "AUTO"), ("manual", "MANUAL")];
const GAIN: &str = "Exposure/MaxGain";

fn exposure(told: &Told) -> Found {
    let mut found = Found::default();
    let mode = told.settings.said("Exposure/Mode");
    let ours = mode.and_then(|mode| MODES.iter().find(|(_, m)| m.eq_ignore_ascii_case(mode)));
    found.tell_if("mode", ours.map(|(ours, _)| *ours));
    for (field, at) in TIMES {
        // -1 stands for "none set" on some.
        let micros = told.number(at).filter(|micros| *micros >= 0.0);
        found.tell_if(field, micros.map(|micros| number(micros / 1000.0)));
    }
    told.tell_scaled(&mut found, "gain_max", GAIN, told.range(GAIN));
    if mode.is_some_and(|mode| mode.eq_ignore_ascii_case("MANUAL")) {
        found.note(
            "It does not measure the light itself now; the two times and the gain are not in use.",
        );
    }
    found
}

fn exposure_modes(told: &Told) -> Vec<&'static str> {
    let may = told.may("Exposure/Mode");
    MODES
        .iter()
        .filter(|(_, theirs)| {
            may.as_ref()
                .is_none_or(|may| may.iter().any(|known| known == theirs))
        })
        .map(|(ours, _)| *ours)
        .collect()
}

#[async_trait]
impl Property for Exposure {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(exposure(&load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let found = exposure(&told);
        let mut limits = Fields::new();
        if found.values.contains_key("mode") {
            limits.insert("mode".to_owned(), choices(exposure_modes(&told)));
        }
        for (field, at) in TIMES {
            if let Some(range) = told.range(at) {
                let range = span(range.min / 1000.0, range.max / 1000.0);
                limits.insert((*field).to_owned(), range);
            }
        }
        if found.values.contains_key("gain_max") {
            limits.insert("gain_max".to_owned(), scale());
        }
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        let before = exposure(&told);
        want.only_told(&before)?;
        let is = sheet.is(&told.key)?;
        if let Some(mode) = want.word("mode", &exposure_modes(&told))?
            && let Some((_, theirs)) = MODES.iter().find(|(ours, _)| *ours == mode)
        {
            set_word(is, "Exposure/Mode", theirs);
        }
        for (field, at) in TIMES {
            let Some(ms) = want.number(field, 0.0, 60_000.0)? else {
                continue;
            };
            // What it has already may be wanted, also where it lies outside of
            // what the device says it takes.
            if before.values.get(*field) == Some(&number(ms)) {
                continue;
            }
            if let Some(range) = told.range(at)
                && !range.holds(ms * 1000.0)
            {
                return Err(want
                    .refuse(
                        field,
                        format!(
                            "is {} here, and can be {} to {}",
                            decimal(ms),
                            decimal(range.min / 1000.0),
                            decimal(range.max / 1000.0)
                        ),
                    )
                    .into());
            }
            if let Some(place) = is.at_mut(at) {
                place.set_text(decimal(ms * 1000.0));
            }
        }
        let time = |at: &str| is.said(at).and_then(real);
        // Two times that were odd before are in nobody's way.
        if TIMES.iter().any(|(field, _)| want.has(field))
            && let (Some(shortest), Some(longest)) = (time(TIMES[0].1), time(TIMES[1].1))
            && longest >= 0.0
            && shortest > longest
        {
            return Err(want
                .refuse("shortest_ms", "is longer than the longest")
                .into());
        }
        set_scaled(is, want, "gain_max", GAIN, told.range(GAIN))?;
        Ok(Done::default())
    }
}

// ---------------------------------------------------------------- day and night

pub(super) struct DayNight;

/// By the filter that keeps the infrared out: in place, the picture has
/// colours.
const FILTER: [(&str, &str); 3] = [("auto", "AUTO"), ("colour", "ON"), ("bw", "OFF")];
const SWITCHING: &str = "Extension/Extension";

/// How long it waits before it changes over; `None` where it says two
/// different times for the two ways.
fn delay(settings: &Element) -> Option<f64> {
    let mut times = settings
        .at(SWITCHING)?
        .each("IrCutFilterAutoAdjustment")
        .map(|entry| entry.said("ResponseTime").and_then(read_lasting));
    let first = times.next()??;
    times
        .all(|time| time == Some(first))
        .then_some(first.as_secs_f64())
}

fn day_night(told: &Told) -> Found {
    let mut found = Found::default();
    let filter = told.settings.said("IrCutFilter");
    let ours = filter.and_then(|word| FILTER.iter().find(|(_, w)| w.eq_ignore_ascii_case(word)));
    found.tell_if("mode", ours.map(|(ours, _)| *ours));
    found.tell_if("delay_s", delay(&told.settings).map(number));
    found
}

fn filters(told: &Told) -> Vec<&'static str> {
    let may = told.may("IrCutFilterModes");
    FILTER
        .iter()
        .filter(|(_, theirs)| {
            may.as_ref()
                .is_none_or(|may| may.iter().any(|known| known == theirs))
        })
        .map(|(ours, _)| *ours)
        .collect()
}

/// The shortest and the longest wait, in seconds.
fn waits(told: &Told) -> Option<(f64, f64)> {
    let range = told
        .options
        .at("Extension/Extension/IrCutFilterAutoAdjustment/ResponseTimeRange")?;
    let time = |name: &str| range.said(name).and_then(read_lasting);
    Some((time("Min")?.as_secs_f64(), time("Max")?.as_secs_f64()))
}

#[async_trait]
impl Property for DayNight {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(day_night(&load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let found = day_night(&told);
        let mut limits = Fields::new();
        if found.values.contains_key("mode") {
            limits.insert("mode".to_owned(), choices(filters(&told)));
        }
        if let (true, Some((min, max))) = (found.values.contains_key("delay_s"), waits(&told)) {
            limits.insert("delay_s".to_owned(), span(min, max));
        }
        Ok(limits)
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        want.only_told(&day_night(&told))?;
        let (from, until) = waits(&told).unwrap_or((0.0, 3600.0));
        let is = sheet.is(&told.key)?;
        if let Some(mode) = want.word("mode", &filters(&told))?
            && let Some((_, theirs)) = FILTER.iter().find(|(ours, _)| *ours == mode)
        {
            set_word(is, "IrCutFilter", theirs);
        }
        if let Some(seconds) = want.number("delay_s", from, until)?
            && delay(is) != Some(seconds)
            && let Some(switching) = is.at_mut(SWITCHING)
        {
            // Both ways, there and back, where it has a time for each.
            for entry in switching
                .elements_mut()
                .filter(|entry| entry.name() == "IrCutFilterAutoAdjustment")
            {
                if let Some(time) = entry.child_mut("ResponseTime") {
                    time.set_text(lasting(std::time::Duration::from_secs_f64(seconds)));
                }
            }
        }
        Ok(Done::default())
    }
}

/// The numbers of an imaging answer as they stand, for whoever asks for it by
/// itself: on the device's own scale, and called so.
pub(crate) fn plain(settings: &Element) -> Value {
    let number_at = |at: &str| settings.said(at).and_then(real).map(number);
    let word_at = |at: &str| settings.said(at).map(str::to_ascii_lowercase);
    json!({
        "scale": "its own",
        "brightness": number_at("Brightness"),
        "contrast": number_at("Contrast"),
        "saturation": number_at("ColorSaturation"),
        "sharpness": number_at("Sharpness"),
        "wide_range": word_at("WideDynamicRange/Mode"),
        "against_light": word_at("BacklightCompensation/Mode"),
        "infrared_filter": word_at("IrCutFilter"),
        "exposure": word_at("Exposure/Mode"),
    })
}
