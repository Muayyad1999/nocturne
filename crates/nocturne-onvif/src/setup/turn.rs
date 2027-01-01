//! How the picture is turned: one setting of the picture, whose other parts
//! (which cut-out of the lens it shows) go back as they came.

use async_trait::async_trait;

use super::{
    Done, Fields, Found, Key, Property, Sheet, Target, Thing, Want, beside, change, choices,
};
use crate::ask::{Args, Request, Unasked};
use crate::clock::truth;
use crate::failure::Failure;
use crate::fault::Fault;
use crate::media::real;
use crate::ns;
use crate::op::Op;
use crate::xml::Element;

pub(super) struct Turned;

/// Our word, how far it is turned clockwise, and whether it is mirrored from
/// left to right after that.
const TURNS: [(&str, u32, bool); 6] = [
    ("none", 0, false),
    ("mirror", 0, true),
    ("flip", 180, true),
    ("half", 180, false),
    ("right", 90, false),
    ("left", 270, false),
];

struct Told {
    key: Key,
    config: Element,
    options: Option<Element>,
}

async fn load(sheet: &mut Sheet<'_>, to: &Target) -> Result<Told, Failure> {
    let picture = sheet.picture_of(to.channel).await?;
    let answer = sheet
        .ask(Op::GetVideoSourceConfigurations2, Args::none())
        .await?;
    let config = answer
        .1
        .each("Configurations")
        .find(|config| config.attribute("token") == Some(&picture))
        .cloned()
        .ok_or_else(|| {
            Failure::Fault(Fault::broken(format!(
                "\"{picture}\" is not on its list of pictures"
            )))
        })?;
    let key = Key::Picture(picture.clone());
    sheet.keep(key.clone(), answer.0, Some(config));
    let options = sheet
        .options(
            beside(answer.0, Op::GetVideoSourceConfigurationOptions2),
            Args::none().with("configuration", picture),
        )
        .await?;
    Ok(Told {
        config: sheet.is(&key)?.clone(),
        options: options.and_then(|answer| answer.1.child("Options").cloned()),
        key,
    })
}

/// How far it is turned and whether it is mirrored; `None` when the device
/// decides that by itself or says something else.
fn turned(config: &Element) -> Option<(u32, bool)> {
    let Some(rotate) = config.at("Extension/Rotate") else {
        return Some((0, false));
    };
    let mirrored = rotate.attribute("Mirror").and_then(truth).unwrap_or(false);
    let degrees = match rotate.said("Mode") {
        Some(mode) if mode.eq_ignore_ascii_case("OFF") => 0,
        Some(mode) if mode.eq_ignore_ascii_case("ON") => match rotate.said("Degree") {
            // On without a number is half a turn.
            None => 180,
            Some(degree) => real(degree)?.rem_euclid(360.0) as u32,
        },
        None => 0,
        _ => return None,
    };
    Some((degrees, mirrored))
}

fn found(told: &Told) -> Found {
    let mut found = Found::default();
    // A device that says nothing about turning, neither how it is nor what it
    // could be, has not told that it is upright.
    let can = told.config.at("Extension/Rotate").is_some()
        || told
            .options
            .as_ref()
            .is_some_and(|options| options.at("Extension/Rotate").is_some());
    if !can {
        found.note("It does not say how the picture is turned.");
        return found;
    }
    let is = turned(&told.config);
    match is.and_then(|is| TURNS.iter().find(|(_, d, m)| (*d, *m) == is)) {
        Some((ours, ..)) => found.tell("turn", *ours),
        None => found.note(match is {
            Some((degrees, _)) => format!("It is turned by {degrees}° and mirrored."),
            None => "It turns the picture by itself.".to_owned(),
        }),
    }
    found
}

/// The turns this device offers.
fn may(told: &Told) -> Vec<&'static str> {
    let rotate = told
        .options
        .as_ref()
        .and_then(|options| options.at("Extension/Rotate"));
    let Some(rotate) = rotate else {
        return TURNS.iter().map(|(ours, ..)| *ours).collect();
    };
    let modes: Vec<String> = rotate
        .each("Mode")
        .map(|mode| mode.text().to_ascii_uppercase())
        .collect();
    let degrees: Vec<u32> = rotate
        .at("DegreeList")
        .map(|list| {
            list.each("Items")
                .filter_map(|item| item.text().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    let mirror = rotate.attribute("Mirror").and_then(truth) == Some(true);
    TURNS
        .iter()
        .filter(|(_, turn, mirrored)| {
            let turns = *turn == 0
                || modes.iter().any(|mode| mode == "ON")
                    // Without a list there is half a turn and nothing else.
                    && (degrees.contains(turn) || degrees.is_empty() && *turn == 180);
            turns && (mirror || !mirrored)
        })
        .map(|(ours, ..)| *ours)
        .collect()
}

#[async_trait]
impl Property for Turned {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure> {
        Ok(found(&load(sheet, to).await?))
    }

    async fn limits(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Fields, Failure> {
        let told = load(sheet, to).await?;
        let mut limits = Fields::new();
        if !found(&told).values.is_empty() {
            limits.insert("turn".to_owned(), choices(may(&told)));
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
        want.only_told(&found(&told))?;
        let Some(turn) = want.word("turn", &may(&told))? else {
            return Ok(Done::default());
        };
        let Some((_, degrees, mirrored)) = TURNS.iter().find(|(ours, ..)| *ours == turn) else {
            return Ok(Done::default());
        };
        if turned(&told.config) == Some((*degrees, *mirrored)) {
            return Ok(Done::default());
        }
        let is = sheet.is(&told.key)?;
        if is.child("Extension").is_none() {
            is.push(Element::new(ns::TT, "Extension"));
        }
        if let Some(extension) = is.child_mut("Extension") {
            if extension.child("Rotate").is_none() {
                extension.insert_before(&["Extension"], Element::new(ns::TT, "Rotate"));
            }
            if let Some(rotate) = extension.child_mut("Rotate") {
                write(rotate, *degrees, *mirrored);
            }
        }
        let restarts = told.options.as_ref().and_then(|options| {
            let rotate = options.at("Extension/Rotate")?;
            truth(rotate.attribute("Reboot")?)
        });
        let mut done = Done::note(
            "What is drawn on the picture (masks, areas of motion) may lie elsewhere afterwards.",
        );
        if restarts == Some(true) {
            done.notes
                .push("It restarts for this, and says so itself.".to_owned());
        }
        Ok(done)
    }
}

fn write(rotate: &mut Element, degrees: u32, mirrored: bool) {
    rotate.remove("Mode");
    rotate.remove("Degree");
    let mode = if degrees == 0 { "OFF" } else { "ON" };
    rotate.insert_before(&["Extension"], Element::new(ns::TT, "Mode").with_text(mode));
    if degrees != 0 {
        rotate.insert_before(
            &["Extension"],
            Element::new(ns::TT, "Degree").with_text(degrees.to_string()),
        );
    }
    // Only where it was said or is wanted: a device from before this attribute
    // existed need not see it.
    if mirrored || rotate.attribute("Mirror").is_some() {
        rotate.set_attribute("Mirror", mirrored.to_string());
    }
}

pub(super) fn request(thing: &Thing) -> Result<Request, Unasked> {
    change(
        beside(thing.told_by, Op::SetVideoSourceConfiguration2),
        Args::none().wholes("configuration", &thing.is),
    )
}
