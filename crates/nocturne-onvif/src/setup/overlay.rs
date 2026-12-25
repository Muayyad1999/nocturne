//! What stands on the picture: its name, the clock, and lines of one's own.
//!
//! The standard knows texts and not what they are for. The clock is the one
//! that shows date and time. The name is one of the plain ones: the one a
//! person said it is, else the one the device marks as such, else the first.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{
    Done, Fields, Found, Key, NEW, Property, Sheet, Target, Thing, Want, beside, change, choices,
    chosen, new_place, number, span,
};
use crate::ask::{Args, Request, Unasked, decimal, sendable};
use crate::clock::truth;
use crate::failure::Failure;
use crate::ns;
use crate::op::{Op, Service};
use crate::xml::Element;

pub(super) struct ChannelName;
pub(super) struct NameText;
pub(super) struct ClockText;
pub(super) struct OwnText;

/// Where new ones are kept among each other, for one lens.
const NEW_CLOCK: u32 = 0;
const NEW_NAME: u32 = 1;
const NEW_OWN: u32 = 2;

/// The four corners by the standard's names, and by ours: how far from the
/// left and from the top, 0 to 1.
const CORNERS: [(&str, f64, f64); 4] = [
    ("UpperLeft", 0.0, 0.0),
    ("UpperRight", 1.0, 0.0),
    ("LowerLeft", 0.0, 1.0),
    ("LowerRight", 1.0, 1.0),
];
/// A text that is made new and may stand anywhere stands this far down: its
/// place is that of its upper edge, and at 1 nobody would see it.
const LOW: f64 = 0.92;

const DATE: &str = "yyyy-MM-dd";
const TIME: &str = "HH:mm:ss";
const WITH_WEEK_DAY: &str = "dddd, MMMM dd, yyyy";
const WEEK_DAY: &str = "dddd";

/// The texts of one picture and what the device says about texts.
struct Told {
    picture: String,
    told_by: Op,
    all: Vec<(Key, Thing)>,
    /// Empty when the device does not say.
    options: Element,
    /// Which of the plain ones a person called the name.
    name: Option<u32>,
}

async fn load(sheet: &mut Sheet<'_>, to: &Target) -> Result<Told, Failure> {
    let answer = sheet.ask(Op::GetOSDs2, Args::none()).await?;
    sheet.keep_list(Op::GetOSDs2, &answer, "OSDs", Key::Text);
    let (picture, all) = sheet
        .on_picture(to.channel, "VideoSourceConfigurationToken")
        .await?;
    let args = Args::none().with("configuration", picture.as_str());
    let options = sheet
        .options(beside(answer.0, Op::GetOSDOptions2), args)
        .await?;
    let options = options.and_then(|answer| answer.1.child("OSDOptions").cloned());
    Ok(Told {
        picture,
        told_by: answer.0,
        all,
        options: options.unwrap_or_else(|| Element::new("", "OSDOptions")),
        name: sheet.names.get(&to.channel).copied(),
    })
}

fn kind(text: &Element) -> Option<&str> {
    text.said("Type")
        .filter(|kind| kind.eq_ignore_ascii_case("Text"))?;
    text.said("TextString/Type")
}

fn is_plain(thing: &Thing) -> bool {
    thing.known().and_then(kind) == Some("Plain")
}

fn is_clock(thing: &Thing) -> bool {
    thing.known().and_then(kind) == Some("DateAndTime")
}

impl Told {
    fn of(&self, is_one: fn(&Thing) -> bool) -> Vec<(Key, Thing)> {
        self.all
            .iter()
            .filter(|(_, thing)| is_one(thing))
            .cloned()
            .collect()
    }

    /// The one that is the name, and whether that is a guess.
    fn name(&self, to: &Target) -> (Option<(Key, Thing)>, bool) {
        let plain = self.of(is_plain);
        let made_here = Key::Text(new_place(to, NEW_NAME), String::new());
        let marked = |(_, thing): &&(Key, Thing)| {
            // An element devices add of their own accord; the standard has no
            // word for it.
            thing.known().is_some_and(|text| {
                text.said("TextString/Extension/ChannelName")
                    .and_then(truth)
                    == Some(true)
            })
        };
        if let Some(mark) = &to.mark {
            let by_mark = plain
                .iter()
                .find(|(key, _)| key.mark().as_ref() == Some(mark));
            return (by_mark.cloned(), false);
        }
        if let Some(said) = self.name {
            return (plain.get(said as usize).cloned(), false);
        }
        let found = plain
            .iter()
            .find(|(key, _)| *key == made_here)
            .or_else(|| plain.iter().find(marked));
        match found {
            Some(found) => (Some(found.clone()), false),
            None => (
                // Lines that were made on this sheet are nobody's name.
                plain
                    .iter()
                    .find(|(key, _)| key.entry().is_some_and(|(place, _)| place < NEW))
                    .cloned(),
                plain.len() > 1,
            ),
        }
    }

    /// The plain ones that are not the name.
    fn own(&self, to: &Target) -> Vec<(Key, Thing)> {
        let unmarked = Target {
            mark: None,
            ..to.clone()
        };
        let name = self.name(&unmarked).0.map(|(key, _)| key);
        let mut plain = self.of(is_plain);
        plain.retain(|(key, _)| Some(key) != name.as_ref());
        plain
    }

    fn clock(&self, to: &Target) -> Option<(Key, Thing)> {
        let clocks = self.of(is_clock);
        chosen(
            &clocks,
            &Target {
                slot: 0,
                ..to.clone()
            },
            new_place(to, NEW_CLOCK),
        )
        .cloned()
    }

    /// The places a text may be at; empty when the device does not say.
    fn places(&self) -> Vec<&str> {
        self.options
            .each("PositionOption")
            .map(Element::text)
            .collect()
    }

    fn may_stand(&self, name: &str) -> bool {
        let places = self.places();
        places.is_empty() || places.contains(&name)
    }

    /// The most texts of a kind, where the device says so.
    fn most(&self, kind: &str) -> Option<usize> {
        self.options
            .child("MaximumNumberOfOSDs")?
            .attribute(kind)?
            .parse()
            .ok()
    }

    fn formats<'t>(&'t self, name: &str) -> Vec<&'t str> {
        self.options
            .child("TextOption")
            .map(|options| options.each(name).map(Element::text).collect())
            .unwrap_or_default()
    }

    /// Limits of the place of any text.
    fn place_limits(&self) -> Value {
        if self.may_stand("Custom") {
            span(0.0, 1.0)
        } else {
            choices([0, 1])
        }
    }

    fn room(&self, want: &Want<'_>, of: &str, is_one: fn(&Thing) -> bool) -> Result<(), Unasked> {
        let there = |is_one: fn(&Thing) -> bool| {
            let is_there = |(_, thing): &&(Key, Thing)| thing.is.is_some() && is_one(thing);
            self.all.iter().filter(is_there).count()
        };
        for (kind, count) in [(of, there(is_one)), ("Total", there(|_| true))] {
            if let Some(most) = self.most(kind)
                && count >= most
            {
                return Err(want.refuse(
                    "enabled",
                    format!("has no room: this device shows {most} such texts and has them"),
                ));
            }
        }
        Ok(())
    }

    /// A text that is not there yet, looking like the ones that are.
    fn new_text(&self, kind: &str, parts: Vec<Element>, (left, top): (f64, f64)) -> Element {
        let alike = |name: &str| {
            self.all
                .iter()
                .filter_map(|(_, thing)| thing.known())
                .find_map(|text| text.at(&format!("TextString/{name}")))
                .cloned()
        };
        let part = |name: &str, text: &str| Element::new(ns::TT, name).with_text(text);
        let mut string = Element::new(ns::TT, "TextString").with(part("Type", kind));
        for part in parts {
            string.push(part);
        }
        for name in ["BackgroundColor", "FontColor", "FontSize"] {
            if let Some(element) = alike(name) {
                let after = ["FontSize", "FontColor", "BackgroundColor", "PlainText"];
                string.insert_before(&after, element);
            }
        }
        let mut position = Element::new(ns::TT, "Position").with(part("Type", "Custom"));
        position.push(pos(left, top));
        let mut text = Element::new(ns::TT, "OSD")
            // The device gives it its mark; the schema wants the word there.
            .with_attribute("token", "")
            .with(part("VideoSourceConfigurationToken", &self.picture))
            .with(part("Type", "Text"))
            .with(position)
            .with(string);
        self.stand(&mut text, left, top);
        text
    }

    /// Puts a text at a place, by the name of a corner where that is exactly
    /// what is meant and the device has it.
    fn stand(&self, text: &mut Element, left: f64, top: f64) {
        let Some(position) = text.child_mut("Position") else {
            return;
        };
        let before = position.said("Type").unwrap_or("").to_owned();
        let near = |a: f64, b: f64| (a - b).abs() < 5e-4;
        let corner = CORNERS
            .iter()
            .find(|(_, x, y)| near(*x, left) && near(*y, top))
            .map(|(name, ..)| *name)
            .filter(|name| before == *name || self.places().contains(name));
        if let Some(corner) = corner {
            if before != corner {
                set_type(position, corner);
                position.remove("Pos");
            }
            return;
        }
        if before != "Custom" {
            set_type(position, "Custom");
            position.remove("Pos");
        }
        match position.child_mut("Pos") {
            // Number by number: what is not to move keeps the device's digits.
            Some(place) => {
                let is = |name: &str| place.attribute(name).and_then(|n| n.parse::<f64>().ok());
                let (x, y) = (is("x"), is("y"));
                if x.is_none_or(|x| !near((x + 1.0) / 2.0, left)) {
                    place.set_attribute("x", decimal(left * 2.0 - 1.0));
                }
                if y.is_none_or(|y| !near((1.0 - y) / 2.0, top)) {
                    place.set_attribute("y", decimal(1.0 - top * 2.0));
                }
            }
            None => position.insert_before(&["Extension"], pos(left, top)),
        }
    }

    /// Checks and writes the wanted place of a text that is there.
    fn move_to(&self, text: &mut Element, want: &Want<'_>) -> Result<(), Unasked> {
        let (left, top) = (
            want.number("left", 0.0, 1.0)?,
            want.number("top", 0.0, 1.0)?,
        );
        if left.is_none() && top.is_none() {
            return Ok(());
        }
        let Some((is_left, is_top)) = place(text) else {
            return Err(want.refuse("left", "is not told by this device"));
        };
        let (left, top) = (left.unwrap_or(is_left), top.unwrap_or(is_top));
        self.fits(want, left, top)?;
        self.stand(text, left, top);
        Ok(())
    }

    fn fits(&self, want: &Want<'_>, left: f64, top: f64) -> Result<(), Unasked> {
        let places = self.places();
        let corner = CORNERS
            .iter()
            .any(|(name, x, y)| *x == left && *y == top && places.contains(name));
        if corner || self.may_stand("Custom") {
            return Ok(());
        }
        let field = if want.has("left") { "left" } else { "top" };
        Err(want.refuse(
            field,
            format!(
                "a text stands in a corner on this device, 0 or 1 each way: {}",
                places.join(", ")
            ),
        ))
    }
}

fn set_type(position: &mut Element, name: &str) {
    match position.child_mut("Type") {
        Some(kind) => kind.set_text(name),
        None => position.insert_before(
            &["Pos", "Extension"],
            Element::new(ns::TT, "Type").with_text(name),
        ),
    }
}

fn pos(left: f64, top: f64) -> Element {
    Element::new(ns::TT, "Pos")
        .with_attribute("x", decimal(left * 2.0 - 1.0))
        .with_attribute("y", decimal(1.0 - top * 2.0))
}

/// How far from the left and from the top, 0 to 1.
fn place(text: &Element) -> Option<(f64, f64)> {
    let position = text.child("Position")?;
    let kind = position.said("Type")?;
    if let Some((_, left, top)) = CORNERS.iter().find(|(name, ..)| *name == kind) {
        return Some((*left, *top));
    }
    let at = |name: &str| position.child("Pos")?.attribute(name)?.parse::<f64>().ok();
    let (x, y) = (at("x")?, at("y")?);
    Some(((x + 1.0) / 2.0, (1.0 - y) / 2.0))
}

/// What any text tells: that it is there, and where.
fn tell_text(found: &mut Found, entry: Option<&(Key, Thing)>) {
    let text = entry.and_then(|(key, thing)| Some((key, thing.is.as_ref()?)));
    found.tell("enabled", text.is_some());
    let Some((key, text)) = text else {
        found.tell("left", Value::Null);
        found.tell("top", Value::Null);
        return;
    };
    found.mark = key.mark();
    match place(text) {
        Some((left, top)) => {
            found.tell("left", number(left));
            found.tell("top", number(top));
        }
        None => found.note("It does not say where it stands."),
    }
}

/// Words for the picture: nothing an XML reader would drop, and one line.
fn words(want: &Want<'_>) -> Result<Option<String>, Unasked> {
    let Some(text) = want.text("text")? else {
        return Ok(None);
    };
    let what = format!("{} text", want.way.property);
    if text.contains(['\n', '\r', '\t']) {
        return Err(want.refuse("text", "is one line"));
    }
    if text.trim() != text {
        // A device drops them, and then what is read back is something else.
        return Err(want.refuse("text", "begins or ends with a space"));
    }
    sendable(&what, text).map(Some)
}

fn set_words(text: &mut Element, words: &str, done: &mut Done) {
    let Some(string) = text.child_mut("TextString") else {
        return;
    };
    if string.said("PlainText").unwrap_or("") == words {
        return;
    }
    string.remove("PlainText");
    string.insert_before(
        &["Extension"],
        Element::new(ns::TT, "PlainText").with_text(words),
    );
    if string.attribute("IsPersistentText").and_then(truth) == Some(false) {
        string.set_attribute("IsPersistentText", "true");
        done.notes.push(
            "Until now it forgot this text at every restart; from here on it keeps it.".to_owned(),
        );
    }
}

/// Takes a text off the device, which is the only way the standard has to
/// hide one.
fn take_off(sheet: &mut Sheet<'_>, key: &Key, want: &Want<'_>) -> Result<Done, Failure> {
    key.is_named(want)?;
    let thing = sheet.thing(key)?;
    let words = thing
        .is
        .as_ref()
        .and_then(|is| is.said("TextString/PlainText"))
        .map(str::to_owned);
    thing.is = None;
    Ok(Done {
        notes: words
            .map(|words| format!("The text \"{words}\" is taken off the device for good."))
            .into_iter()
            .collect(),
        entry: Some(key.clone()),
    })
}

/// Brings back one that was taken off on this sheet.
fn bring_back(sheet: &mut Sheet<'_>, key: &Key, want: &Want<'_>) -> Result<(), Failure> {
    key.is_named(want)?;
    let thing = sheet.thing(key)?;
    if thing.is.is_none() {
        thing.is = thing.was.clone();
    }
    Ok(())
}

// -------------------------------------------------------------------- the name

fn channel_name(told: &Told, to: &Target) -> Found {
    let (entry, unsure) = told.name(to);
    let mut found = Found::default();
    let text = entry
        .as_ref()
        .and_then(|(key, thing)| Some((key, thing.is.as_ref()?)));
    match text {
        Some((key, text)) => {
            found.mark = key.mark();
            found.tell("text", text.said("TextString/PlainText").unwrap_or(""));
        }
        None => {
            found.tell("text", Value::Null);
            found.note("No name stands on the picture.");
        }
    }
    if unsure {
        let all: Vec<String> = told
            .of(is_plain)
            .iter()
            .filter_map(|(_, thing)| thing.is.as_ref()?.said("TextString/PlainText"))
            .map(|text| format!("\"{text}\""))
            .collect();
        found.note(format!(
            "There are {} texts on the picture, and the device does not say which is the name: \
             {}. The first is taken.",
            all.len(),
            all.join(", ")
        ));
    }
    found
}

#[async_trait]
impl Property for ChannelName {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(channel_name(&load(sheet, to).await?, to))
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        if want.is_null("text") {
            return match told.name(to).0 {
                Some((key, _)) => take_off(sheet, &key, want),
                None => Ok(Done::default()),
            };
        }
        let Some(words) = words(want)? else {
            return Ok(Done::default());
        };
        let mut done = Done::default();
        let key = match told.name(to).0 {
            Some((key, _)) => key,
            None => {
                told.room(want, "PlainText", is_plain)?;
                let key = Key::Text(new_place(to, NEW_NAME), String::new());
                let low = if told.places().contains(&"LowerLeft") {
                    1.0
                } else {
                    LOW
                };
                let text = told.new_text(
                    "Plain",
                    vec![Element::new(ns::TT, "PlainText").with_text(&*words)],
                    (0.0, low),
                );
                sheet.make(key.clone(), told.told_by, text);
                done.notes
                    .push("It is written on the picture anew, at the lower left.".to_owned());
                key
            }
        };
        bring_back(sheet, &key, want)?;
        set_words(sheet.is(&key)?, &words, &mut done);
        done.entry = Some(key);
        Ok(done)
    }
}

#[async_trait]
impl Property for NameText {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        let told = load(sheet, to).await?;
        let (entry, unsure) = told.name(to);
        let mut found = Found::default();
        tell_text(&mut found, entry.as_ref());
        if unsure {
            found.note("The first of several texts is taken for the name.");
        }
        Ok(found)
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let place = |name: &str| (name.to_owned(), told.place_limits());
        Ok([place("left"), place("top")].into_iter().collect())
    }

    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure> {
        let told = load(sheet, to).await?;
        let Some((key, _)) = told.name(to).0 else {
            return if want.flag("enabled")? == Some(true) {
                Err(want
                    .refuse(
                        "enabled",
                        "needs the words first: there is no name to show (name.channel)",
                    )
                    .into())
            } else {
                Ok(Done::default())
            };
        };
        if want.flag("enabled")? == Some(false) {
            return take_off(sheet, &key, want);
        }
        bring_back(sheet, &key, want)?;
        told.move_to(sheet.is(&key)?, want)?;
        Ok(Done {
            entry: Some(key),
            ..Done::default()
        })
    }
}

// ------------------------------------------------------------------- the clock

/// `true` where date and time are two texts. Our words have one place for
/// both, and moving one of them alone is not what anybody asked for.
fn in_two(told: &Told) -> bool {
    let part = |thing: &Thing| matches!(thing.known().and_then(kind), Some("Date" | "Time"));
    !told.all.iter().any(|(_, thing)| is_clock(thing))
        && told.all.iter().any(|(_, thing)| part(thing))
}

#[async_trait]
impl Property for ClockText {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        let told = load(sheet, to).await?;
        let mut found = Found::default();
        if in_two(&told) {
            found.note(
                "Date and time are two texts on this device; they are changed on its own page.",
            );
            return Ok(found);
        }
        let entry = told.clock(to);
        tell_text(&mut found, entry.as_ref());
        match entry.and_then(|(_, thing)| thing.is) {
            Some(text) => found.tell_if(
                "week_day",
                text.said("TextString/DateFormat")
                    .map(|format| format.contains(WEEK_DAY)),
            ),
            None => found.tell("week_day", Value::Null),
        }
        Ok(found)
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let mut limits = Fields::new();
        limits.insert("left".to_owned(), told.place_limits());
        limits.insert("top".to_owned(), told.place_limits());
        let formats = told.formats("DateFormat");
        if !formats.is_empty() {
            let with = formats.iter().any(|format| format.contains(WEEK_DAY));
            let without = formats.iter().any(|format| !format.contains(WEEK_DAY));
            let may: Vec<bool> = [(true, with), (false, without)]
                .into_iter()
                .filter_map(|(word, may)| may.then_some(word))
                .collect();
            limits.insert("week_day".to_owned(), choices(may));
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
        want.only_told(&self.read(sheet, to).await?)?;
        let enabled = want.flag("enabled")?;
        let entry = told.clock(to);
        if enabled == Some(false) {
            return match entry {
                Some((key, _)) => take_off(sheet, &key, want),
                None => Ok(Done::default()),
            };
        }
        let key = match entry {
            Some((key, _)) => key,
            None if enabled != Some(true) => return Ok(Done::default()),
            None => {
                told.room(want, "DateAndTime", is_clock)?;
                let first = |name: &str, usual: &str| {
                    let offered = told.formats(name);
                    let plain = offered.iter().find(|f| !f.contains(WEEK_DAY));
                    let format = match offered.contains(&usual) {
                        true => usual,
                        false => plain.or(offered.first()).copied().unwrap_or(usual),
                    };
                    Element::new(ns::TT, name).with_text(format)
                };
                let key = Key::Text(new_place(to, NEW_CLOCK), String::new());
                let parts = vec![first("DateFormat", DATE), first("TimeFormat", TIME)];
                let text = told.new_text("DateAndTime", parts, (0.0, 0.0));
                sheet.make(key.clone(), told.told_by, text);
                key
            }
        };
        bring_back(sheet, &key, want)?;
        told.move_to(sheet.is(&key)?, want)?;
        if let Some(week_day) = want.flag("week_day")?.filter(|_| !want.is_null("week_day")) {
            let text = sheet.is(&key)?;
            let before = text.said("TextString/DateFormat").unwrap_or("").to_owned();
            if before.contains(WEEK_DAY) != week_day {
                let format = date_format(&told.formats("DateFormat"), &before, week_day)
                    .ok_or_else(|| {
                        want.refuse(
                            "week_day",
                            if week_day {
                                "is in none of the forms this device writes a date in"
                            } else {
                                "is in every form this device writes a date in"
                            },
                        )
                    })?;
                if let Some(place) = text.at_mut("TextString/DateFormat") {
                    place.set_text(format);
                }
            }
        }
        Ok(Done {
            entry: Some(key),
            ..Done::default()
        })
    }
}

/// The form of a date with or without the weekday that is nearest to the one
/// before; the standard's own where the device does not list what it has.
fn date_format(offered: &[&str], before: &str, week_day: bool) -> Option<String> {
    let bare = before.replace("dddd, ", "");
    let nearest = if week_day {
        format!("dddd, {before}")
    } else {
        bare
    };
    if offered.is_empty() {
        return Some(if week_day { WITH_WEEK_DAY } else { DATE }.to_owned());
    }
    if offered.contains(&nearest.as_str()) {
        return Some(nearest);
    }
    offered
        .iter()
        .find(|format| format.contains(WEEK_DAY) == week_day)
        .map(|format| (*format).to_owned())
}

// ----------------------------------------------------------- lines of one's own

#[async_trait]
impl Property for OwnText {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        let told = load(sheet, to).await?;
        let own = told.own(to);
        let is_there = |(_, thing): &&(Key, Thing)| thing.is.is_some();
        let mut found = Found {
            slots: Some(own.iter().filter(is_there).count() as u32),
            ..Found::default()
        };
        let entry = chosen(&own, to, new_place(to, NEW_OWN));
        tell_text(&mut found, entry);
        let words = entry
            .and_then(|(_, thing)| thing.is.as_ref())
            .map(|text| text.said("TextString/PlainText").unwrap_or("").to_owned());
        found.tell("text", words.map_or(Value::Null, Value::from));
        Ok(found)
    }

    /// Beside the fields `slots`, the most lines there may be, the name among
    /// them.
    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let mut limits = Fields::new();
        limits.insert("left".to_owned(), told.place_limits());
        limits.insert("top".to_owned(), told.place_limits());
        if let Some(most) = told.most("PlainText") {
            limits.insert("slots".to_owned(), json!({ "max": most }));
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
        let own = told.own(to);
        let entry = chosen(&own, to, new_place(to, NEW_OWN)).map(|(key, _)| key.clone());
        let enabled = want.flag("enabled")?;
        if enabled == Some(false) || want.is_null("text") {
            return match entry {
                Some(key) => take_off(sheet, &key, want),
                None => Ok(Done::default()),
            };
        }
        let words = words(want)?;
        let mut done = Done::default();
        let key = match (entry, &words) {
            (Some(key), _) => key,
            (None, None) if enabled != Some(true) => return Ok(done),
            (None, None) => {
                return Err(want
                    .refuse("text", "is needed for a line that is new")
                    .into());
            }
            (None, Some(words)) => {
                told.room(want, "PlainText", is_plain)?;
                let part = |field: &str| {
                    want.number(field, 0.0, 1.0)?
                        .ok_or_else(|| want.refuse(field, "is needed for a line that is new"))
                };
                let at = (part("left")?, part("top")?);
                told.fits(want, at.0, at.1)?;
                let key = Key::Text(new_place(to, NEW_OWN), String::new());
                let words = Element::new(ns::TT, "PlainText").with_text(&**words);
                let text = told.new_text("Plain", vec![words], at);
                sheet.make(key.clone(), told.told_by, text);
                key
            }
        };
        bring_back(sheet, &key, want)?;
        let text = sheet.is(&key)?;
        told.move_to(text, want)?;
        if let Some(words) = words {
            set_words(text, &words, &mut done);
        }
        done.entry = Some(key);
        Ok(done)
    }
}

pub(super) fn request(thing: &Thing) -> Result<Request, Unasked> {
    let op = |newer: Op| {
        // By the service that told it; one it never told, by the same one the
        // others came from.
        if thing.told_by.service() == Service::Media2 {
            newer
        } else {
            beside(thing.told_by, newer)
        }
    };
    match (&thing.was, &thing.is) {
        (Some(was), None) => change(
            op(Op::DeleteOSD2),
            Args::none().with("osd", was.attribute("token").unwrap_or("")),
        ),
        (None, is) => change(op(Op::CreateOSD2), Args::none().wholes("osd", is)),
        (Some(_), is) => change(op(Op::SetOSD2), Args::none().wholes("osd", is)),
    }
}
