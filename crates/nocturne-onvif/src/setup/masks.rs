//! What is blacked out on the picture, as far as it is a rectangle.

use async_trait::async_trait;
use serde_json::{Value, json};

use super::{
    Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, change, chosen, new_place,
    number, span,
};
use crate::ask::{Args, Request, Unasked, decimal};
use crate::clock::truth;
use crate::failure::Failure;
use crate::ns;
use crate::op::Op;
use crate::xml::Element;

pub(super) struct Masks;

const SIDES: [&str; 4] = ["left", "top", "right", "bottom"];
/// Two sides nearer to each other than this enclose nothing.
const THIN: f64 = 0.001;

struct Told {
    /// The mark of the picture they lie on.
    picture: String,
    masks: Vec<(Key, Thing)>,
    /// The most there may be on one picture, where the device says so.
    most: Option<usize>,
    kinds: Vec<String>,
}

async fn load(sheet: &mut Sheet<'_>, to: &Target) -> Result<Told, Failure> {
    let answer = sheet.ask(Op::GetMasks, Args::none()).await?;
    sheet.keep_list(Op::GetMasks, &answer, "Masks", Key::Mask);
    let (picture, masks) = sheet.on_picture(to.channel, "ConfigurationToken").await?;
    let args = Args::none().with("configuration", picture.as_str());
    let options = sheet.options(Op::GetMaskOptions, args).await?;
    let options = options
        .as_ref()
        .and_then(|answer| answer.1.child("Options"));
    Ok(Told {
        most: options.and_then(|options| options.said("MaxMasks")?.parse().ok()),
        kinds: options
            .map(|options| options.each("Types").map(|t| t.text().to_owned()).collect())
            .unwrap_or_default(),
        picture,
        masks,
    })
}

/// Left, top, right and bottom from 0 to 1, from the upper left corner; `None`
/// for any other shape. The standard counts from -1 to 1 and upwards.
fn sides(mask: &Element) -> Option<[f64; 4]> {
    let points: Vec<(f64, f64)> = mask
        .child("Polygon")?
        .each("Point")
        .map(|point| {
            let at = |name: &str| point.attribute(name)?.parse::<f64>().ok();
            Some((at("x")?, at("y")?))
        })
        .collect::<Option<_>>()?;
    let least = |of: fn(&(f64, f64)) -> f64| points.iter().map(of).fold(f64::INFINITY, f64::min);
    let most = |of: fn(&(f64, f64)) -> f64| points.iter().map(of).fold(f64::NEG_INFINITY, f64::max);
    let (left, right) = (least(|p| p.0), most(|p| p.0));
    let (bottom, top) = (least(|p| p.1), most(|p| p.1));
    let near = |a: f64, b: f64| (a - b).abs() < THIN;
    let corners = [(left, top), (right, top), (right, bottom), (left, bottom)];
    let is_at = |p: &(f64, f64), corner: &(f64, f64)| near(p.0, corner.0) && near(p.1, corner.1);
    // Four corners, or five points where the first is said again at the end.
    let is_rectangle = right - left > THIN
        && top - bottom > THIN
        && corners.iter().all(|c| points.iter().any(|p| is_at(p, c)))
        && points.iter().all(|p| corners.iter().any(|c| is_at(p, c)));
    is_rectangle.then(|| {
        [
            (left + 1.0) / 2.0,
            (1.0 - top) / 2.0,
            (right + 1.0) / 2.0,
            (1.0 - bottom) / 2.0,
        ]
    })
}

fn found(told: &Told, to: &Target) -> Found {
    let is_there = |(_, thing): &&(Key, Thing)| thing.is.is_some();
    let mut found = Found {
        slots: Some(told.masks.iter().filter(is_there).count() as u32),
        ..Found::default()
    };
    let Some((key, mask)) = chosen(&told.masks, to, new_place(to, 0))
        .and_then(|(key, thing)| Some((key, thing.is.as_ref()?)))
    else {
        found.tell("enabled", false);
        for side in SIDES {
            found.tell(side, Value::Null);
        }
        return found;
    };
    found.mark = key.mark();
    found.tell_if("enabled", mask.said("Enabled").and_then(truth));
    match sides(mask) {
        Some(sides) => {
            for (name, side) in SIDES.into_iter().zip(sides) {
                found.tell(name, number(side));
            }
        }
        None => found.note(
            "This mask is no rectangle. It can be switched on and off here; its shape is \
             changed on the camera's own page.",
        ),
    }
    found
}

#[async_trait]
impl Property for Masks {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(found(&load(sheet, to).await?, to))
    }

    /// Beside the sides `slots`, the most masks one picture may have.
    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let mut limits: Fields = SIDES
            .into_iter()
            .map(|side| (side.to_owned(), span(0.0, 1.0)))
            .collect();
        if let Some(most) = told.most {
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
        want.only_told(&found(&told, to))?;
        let place = new_place(to, 0);
        let entry = chosen(&told.masks, to, place);
        let enabled = want.flag("enabled")?;

        let gone = SIDES.iter().filter(|side| want.is_null(side)).count();
        if gone != 0 {
            if gone != SIDES.len() || enabled == Some(true) {
                return Err(want
                    .refuse(
                        SIDES.iter().find(|side| want.is_null(side)).unwrap_or(&""),
                        "a mask has all four sides or is not there",
                    )
                    .into());
            }
            return Ok(match entry {
                Some((key, _)) => {
                    let key = key.clone();
                    key.is_named(want)?;
                    sheet.thing(&key)?.is = None;
                    Done {
                        notes: vec!["What it covered is on the picture again.".to_owned()],
                        entry: Some(key),
                    }
                }
                None => Done::default(),
            });
        }

        let mut wanted = [None; 4];
        for (side, name) in wanted.iter_mut().zip(SIDES) {
            *side = want.number(name, 0.0, 1.0)?;
        }
        let key = match entry {
            Some((key, _)) => key.clone(),
            None if wanted.iter().all(Option::is_none) && enabled != Some(true) => {
                return Ok(Done::default());
            }
            None => {
                let key = Key::Mask(place, String::new());
                let mask = new_mask(&told, wanted, want)?;
                sheet.make(key.clone(), Op::GetMasks, mask);
                key
            }
        };
        key.is_named(want)?;
        // One that was taken away on this sheet and is wanted after all.
        let thing = sheet.thing(&key)?;
        if thing.is.is_none() {
            thing.is = thing.was.clone();
        }
        let is = sheet.is(&key)?;
        if let Some(before) = sides(is) {
            let mut after = before;
            for (after, wanted) in after.iter_mut().zip(wanted) {
                *after = wanted.unwrap_or(*after);
            }
            for (first, second) in [(0, 2), (1, 3)] {
                if after[second] - after[first] < THIN {
                    return Err(want
                        .refuse(SIDES[second], format!("must be more than {}", SIDES[first]))
                        .into());
                }
            }
            lay(is, before, after);
        }
        let mut done = Done {
            entry: Some(key),
            ..Done::default()
        };
        if let Some(enabled) = enabled
            && is.said("Enabled").and_then(truth) != Some(enabled)
        {
            if let Some(place) = is.child_mut("Enabled") {
                place.set_text(enabled.to_string());
            }
            if !enabled {
                done.notes
                    .push("What it covers is on the picture again.".to_owned());
            }
        }
        Ok(done)
    }
}

/// Moves the corners, each where it was named before: some devices take the
/// first point for the one they draw from.
fn lay(mask: &mut Element, before: [f64; 4], after: [f64; 4]) {
    let near = |a: f64, b: f64| (a - b).abs() < THIN;
    let Some(polygon) = mask.child_mut("Polygon") else {
        return;
    };
    for point in polygon.elements_mut().filter(|e| e.name() == "Point") {
        let at = |name: &str| point.attribute(name).and_then(|n| n.parse::<f64>().ok());
        let (Some(x), Some(y)) = (at("x"), at("y")) else {
            continue;
        };
        let across = if near((x + 1.0) / 2.0, before[0]) {
            0
        } else {
            2
        };
        let down = if near((1.0 - y) / 2.0, before[1]) {
            1
        } else {
            3
        };
        if !near(before[across], after[across]) {
            point.set_attribute("x", decimal(after[across] * 2.0 - 1.0));
        }
        if !near(before[down], after[down]) {
            point.set_attribute("y", decimal(1.0 - after[down] * 2.0));
        }
    }
}

fn new_mask(told: &Told, sides: [Option<f64>; 4], want: &Want<'_>) -> Result<Element, Unasked> {
    let there: Vec<&Element> = told
        .masks
        .iter()
        .filter_map(|(_, t)| t.is.as_ref())
        .collect();
    if let Some(most) = told.most
        && there.len() >= most
    {
        return Err(want.refuse(
            "enabled",
            format!("has no room: this device keeps {most} masks for a picture and has them"),
        ));
    }
    let mut all = [0.0; 4];
    for ((side, wanted), name) in all.iter_mut().zip(sides).zip(SIDES) {
        *side = wanted.ok_or_else(|| want.refuse(name, "is needed for a mask that is new"))?;
    }
    let [left, top, right, bottom] = all;
    let point = |x: f64, y: f64| {
        Element::new(ns::TT, "Point")
            .with_attribute("x", decimal(x * 2.0 - 1.0))
            .with_attribute("y", decimal(1.0 - y * 2.0))
    };
    let polygon = Element::new(ns::MEDIA2, "Polygon")
        .with(point(left, top))
        .with(point(right, top))
        .with(point(right, bottom))
        .with(point(left, bottom));
    // As the ones that are there, so that one picture has one kind of mask;
    // some devices have only one for all.
    let kind = there
        .first()
        .and_then(|mask| mask.said("Type"))
        .or_else(|| {
            told.kinds
                .iter()
                .map(String::as_str)
                .find(|k| *k == "Color")
        })
        .or(told.kinds.first().map(String::as_str))
        .unwrap_or("Color");
    let part = |name: &str, text: &str| Element::new(ns::MEDIA2, name).with_text(text);
    let mut mask = Element::new(ns::MEDIA2, "Mask")
        .with(part("ConfigurationToken", &told.picture))
        .with(polygon)
        .with(part("Type", kind));
    if let Some(colour) = there.first().and_then(|mask| mask.child("Color")) {
        mask.push(colour.clone());
    }
    Ok(mask.with(part("Enabled", "true")))
}

pub(super) fn request(thing: &Thing) -> Result<Request, Unasked> {
    match (&thing.was, &thing.is) {
        (Some(was), None) => change(
            Op::DeleteMask,
            Args::none().with("mask", was.attribute("token").unwrap_or("")),
        ),
        (None, is) => change(Op::CreateMask, Args::none().wholes("mask", is)),
        (Some(_), is) => change(Op::SetMask, Args::none().wholes("mask", is)),
    }
}
