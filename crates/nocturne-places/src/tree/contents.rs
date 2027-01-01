//! What stands at a place, and what stands nowhere yet: `places.contents`.

use std::collections::{HashMap, HashSet};

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{Names, Ref, RefKind, fold, in_order as as_people_sort};
use nocturne_cabling::model::{
    At, Basis, Beside, CountedFrom, Face, Frame, GearKind, GearState, Half, OtherOwner,
};
use nocturne_cabling::op::Said;
use serde::{Deserialize, Serialize};

use super::list::in_order;
use super::{Page, PathPart, Rows, basis_of};
use crate::ops::{one_named, refused};
use crate::picture::{self, State, View};

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContentsParams {
    #[serde(rename = "ref")]
    pub of: Option<Said>,
    pub tray: Option<Tray>,
    pub deep: bool,
    pub kinds: Vec<GearKind>,
    pub q: Option<String>,
    pub limit: Option<usize>,
    pub cursor: Option<String>,
}

/// What is in no place of the tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tray {
    /// Nobody wrote where it is.
    WithoutPlace,
    /// Somebody wrote that it has none.
    Nowhere,
}

#[derive(Clone, Debug, Serialize)]
pub struct ThingRow {
    #[serde(rename = "ref")]
    pub of: Ref,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub kind: GearKind,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PathPart>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ports: Option<String>,
    pub state: State,
    #[serde(skip_serializing_if = "OtherOwner::is_us")]
    pub belongs: OtherOwner,
    #[serde(skip_serializing_if = "is_in_place")]
    pub standing: GearState,
    /// Somebody wrote "do not touch" on it. Why stands on its own page.
    pub keep_off: bool,
    pub basis: Basis,
}

fn is_in_place(state: &GearState) -> bool {
    *state == GearState::InPlace
}

impl ThingRow {
    pub fn of(view: &View<'_>, of: &Ref, now: i64) -> ThingRow {
        let gear = view.gear(of);
        let place = view.inside(of);
        ThingRow {
            of: of.clone(),
            device_id: view.device_id(of).map(str::to_owned),
            kind: view.kind(of),
            name: view.name(of),
            at: gear
                .and_then(|gear| gear.at.as_ref())
                .map(|at| at_in_words(view, at, place.as_ref())),
            place: place.and_then(|place| PathPart::of(view, &place)),
            model: gear
                .and_then(|gear| gear.model.clone())
                .or_else(|| view.device(of).and_then(|device| device.model.clone())),
            ports: gear.and_then(|gear| gear.ports.clone()),
            state: view.state(of, now),
            belongs: gear.map(|gear| gear.belongs).unwrap_or_default(),
            standing: gear.map(|gear| gear.state).unwrap_or_default(),
            keep_off: gear.is_some_and(|gear| gear.rec.keep_off.is_some()),
            basis: basis_of(view, of),
        }
    }
}

/// Where exactly, as somebody would say it: "unit 12", "above the door".
pub fn at_in_words(view: &View<'_>, at: &At, place: Option<&Ref>) -> String {
    match at {
        At::Units {
            u,
            h,
            face,
            half,
            third,
            ..
        } => {
            let frame = place
                .and_then(|place| view.place(place))
                .and_then(|place| place.frame.as_ref());
            let mut words = units(frame, *u, *h);
            if let Some(half) = half {
                words.push_str(match half {
                    Half::Left => ", left half",
                    Half::Right => ", right half",
                });
            }
            if let Some(third) = third {
                words.push_str(match third {
                    1 => ", left third",
                    2 => ", middle third",
                    _ => ", right third",
                });
            }
            if *face == Face::Rear {
                words.push_str(", at the rear");
            }
            words
        }
        At::Beside { beside, .. } => match beside {
            Beside::Left => "beside the rack, left".into(),
            Beside::Right => "beside the rack, right".into(),
        },
        At::On { on, .. } => format!("on {}", view.name(on)),
        At::Spot { spot } => spot.clone(),
    }
}

/// Half units from the bottom as the numbers that stand on the rails.
fn units(frame: Option<&Frame>, u: u32, h: u32) -> String {
    let first = frame.and_then(|frame| frame.first).unwrap_or(1);
    let number = |half: u32| match frame {
        Some(frame) if frame.from == CountedFrom::Top => {
            first + frame.units.saturating_sub(1 + half / 2)
        }
        _ => first + half / 2,
    };
    let (bottom, top) = (number(u), number(u + h.max(1) - 1));
    let (low, high) = (bottom.min(top), bottom.max(top));
    if low != high {
        return format!("units {low} to {high}");
    }
    match (h, u % 2) {
        (1, 0) => format!("unit {low}, lower half"),
        (1, _) => format!("unit {low}, upper half"),
        _ => format!("unit {low}"),
    }
}

/// Whether a thing answers to what somebody typed: a part of any of its
/// names, its addresses or its model, spelled as they like.
struct Typed(Vec<String>);

impl Typed {
    fn of(text: &str) -> Option<Typed> {
        let folded = fold(text);
        (!folded.is_empty()).then(|| Typed(folded.keys().map(str::to_owned).collect()))
    }

    fn is_in(&self, text: &str) -> bool {
        let folded = fold(text);
        folded
            .keys()
            .any(|key| self.0.iter().any(|typed| key.contains(typed.as_str())))
    }

    fn fits(&self, view: &View<'_>, of: &Ref) -> bool {
        let written = view.records.names(of).iter();
        let read = view
            .device(of)
            .into_iter()
            .flat_map(|device| device.names().iter());
        written.chain(read).any(|name| {
            name.keys()
                .any(|key| self.0.iter().any(|typed| key.contains(typed.as_str())))
        }) || view
            .gear(of)
            .and_then(|gear| gear.model.as_deref())
            .or_else(|| view.device(of).and_then(|device| device.model.as_deref()))
            .is_some_and(|model| self.is_in(model))
    }
}

pub fn contents(app: &App, params: &ContentsParams) -> AppResult<Rows<ThingRow>> {
    let page = Page::of(params.limit, params.cursor.as_deref())?;
    let picture = picture::now(app)?;
    let view = picture.view();
    let mut all = match (&params.of, params.tray) {
        (Some(_), Some(_)) => {
            return Err(AppError::invalid(
                "`ref` is a place, and `tray` what is in none: send one of them",
            ));
        }
        (Some(said), None) => {
            let of = one_named(&view, said.as_str(), &[RefKind::Place])
                .map_err(|problem| refused(&problem))?;
            let mut places = vec![of.clone()];
            if params.deep {
                places.extend(view.below(&of));
            }
            places
                .iter()
                .flat_map(|place| view.records.things(Some(place)).to_vec())
                .collect()
        }
        (None, Some(tray)) => in_tray(&view, tray),
        (None, None) => view.things().collect::<Vec<Ref>>(),
    };
    if !params.kinds.is_empty() {
        all.retain(|of| params.kinds.contains(&view.kind(of)));
    }
    if let Some(typed) = params.q.as_deref().and_then(Typed::of) {
        all.retain(|of| typed.fits(&view, of));
    }
    // By their places as the tree has them, and by name; what is in none
    // comes last.
    let order: HashMap<Ref, usize> = in_order(&view)
        .into_iter()
        .enumerate()
        .map(|(n, place)| (place, n))
        .collect();
    all.sort_by_cached_key(|of| {
        let place = view
            .inside(of)
            .and_then(|place| order.get(&place).copied())
            .unwrap_or(usize::MAX);
        (place, as_people_sort(&view.name(of)), of.clone())
    });
    let (rows, next) = page.cut(&all, Ref::to_string);
    let now = now_ms();
    Ok(Rows {
        rows: rows.iter().map(|of| ThingRow::of(&view, of, now)).collect(),
        next,
        total: all.len(),
    })
}

/// The same things that `places.list` counts under that word.
fn in_tray(view: &View<'_>, tray: Tray) -> Vec<Ref> {
    let mut seen = HashSet::new();
    view.things()
        .filter(|of| view.counts(of) && view.inside(of).is_none() && view.lab(of).is_none())
        .filter(|of| {
            let has_none = view.gear(of).is_some_and(|gear| gear.nowhere.is_some());
            has_none == (tray == Tray::Nowhere)
        })
        .filter(|of| seen.insert(of.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    #[test]
    fn units_are_said_as_they_stand_on_the_rails() {
        // As a rack of 42 units is sent, and no more.
        let up: Frame =
            serde_json::from_value(json!({"form": "cabinet", "units": 42})).expect("a frame");
        let down = Frame {
            from: CountedFrom::Top,
            ..up.clone()
        };
        // Unit 12, two units, the upper half of unit 1.
        assert_eq!(units(Some(&up), 22, 2), "unit 12");
        assert_eq!(units(Some(&up), 22, 4), "units 12 to 13");
        assert_eq!(units(Some(&up), 1, 1), "unit 1, upper half");
        // The same places on rails that are counted from the top.
        assert_eq!(units(Some(&down), 22, 2), "unit 31");
        assert_eq!(units(Some(&down), 22, 4), "units 30 to 31");
        assert_eq!(units(Some(&down), 82, 2), "unit 1");
        assert_eq!(units(None, 0, 2), "unit 1");
    }
}
