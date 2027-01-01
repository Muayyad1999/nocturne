//! Where these are, for a column in somebody else's list: `places.of`.

use nocturne_app::{App, AppError, AppResult};
use nocturne_cabling::ident::{self, Names, Ref, RefKind, Wanted};
use nocturne_cabling::model::{Basis, Nowhere};
use serde::{Deserialize, Serialize};

use super::contents::at_in_words;
use super::hangs::{self, HangsOn};
use super::{PathPart, Rows, basis_of, path_to};
use crate::picture::{self, View};

const MOST: usize = 2_000;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OfParams {
    pub refs: Option<Vec<String>>,
    pub device_ids: Option<Vec<String>>,
    pub macs: Option<Vec<String>>,
}

/// How it is known where something is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FromWhat {
    Written,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlaceOf {
    pub id: String,
    #[serde(rename = "ref")]
    pub of: Ref,
    /// From the top, with itself at the end.
    pub path: Vec<PathPart>,
    pub sure: bool,
    pub basis: Basis,
    pub from: FromWhat,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct OfRow {
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Ref>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceOf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nowhere: Option<Nowhere>,
    /// Where in its place, in words: "above the door", "unit 12".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// What it hangs on, by the cables somebody wrote. Missing: nobody did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<HangsOn>,
}

/// The place somebody wrote for it: its own, for a port that of its thing. A
/// place is where it is itself.
pub fn written_place(view: &View<'_>, of: &Ref) -> Option<PlaceOf> {
    let place = if of.is(RefKind::Place) {
        of.clone()
    } else {
        view.inside(of)?
    };
    let own = PathPart::of(view, &place)?;
    let mut path = path_to(view, &place);
    path.push(own);
    // Whoever put the thing there says so, and not who made the place.
    let said_by = of.gear_of_port().unwrap_or_else(|| of.clone());
    Some(PlaceOf {
        id: place.id().to_owned(),
        of: place,
        path,
        sure: true,
        basis: basis_of(view, &said_by),
        from: FromWhat::Written,
    })
}

fn row(view: &View<'_>, of: Option<&Ref>) -> OfRow {
    let Some(of) = of else {
        return OfRow::default();
    };
    let gear = of.gear_of_port().unwrap_or_else(|| of.clone());
    let place = written_place(view, of);
    let written = view.gear(&gear);
    OfRow {
        at: place.as_ref().and_then(|place| {
            let at = written?.at.as_ref()?;
            Some(at_in_words(view, at, Some(&place.of)))
        }),
        place,
        nowhere: written.and_then(|gear| gear.nowhere),
        on: hangs::hangs_on(view, &gear),
        ..OfRow::default()
    }
}

pub fn of(app: &App, params: &OfParams) -> AppResult<Rows<OfRow>> {
    let asked = [&params.refs, &params.device_ids, &params.macs];
    let mut named = asked.into_iter().flatten();
    let (Some(all), None) = (named.next(), named.next()) else {
        return Err(AppError::invalid(
            "Send one of `refs`, `device_ids` and `macs`",
        ));
    };
    if all.len() > MOST {
        return Err(AppError::invalid(format!(
            "{} at once are more than {MOST}",
            all.len()
        )));
    }
    let picture = picture::now(app)?;
    let view = picture.view();
    let rows = all.iter().map(|text| {
        if params.refs.is_some() {
            let of = Ref::parse(text).and_then(|of| view.canonical(&of));
            OfRow {
                of: Ref::parse(text),
                ..row(&view, of.as_ref())
            }
        } else if params.device_ids.is_some() {
            let of = view.canonical(&view.thing_of(text));
            OfRow {
                device_id: Some(text.clone()),
                ..row(&view, of.as_ref())
            }
        } else {
            let found = ident::mac(text)
                .and_then(|mac| ident::find(&view, &mac, Wanted::of(&[RefKind::Gear])).ok());
            OfRow {
                mac: Some(text.clone()),
                // Asked for by what it is not called, so whose it is, is an answer.
                of: found.as_ref().map(|found| found.of.clone()),
                ..row(&view, found.as_ref().map(|found| &found.of))
            }
        }
    });
    Ok(Rows::all(rows.collect()))
}
