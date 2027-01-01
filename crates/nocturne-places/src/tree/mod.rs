//! The tree of places, one place, what is in it: `places.list`, `.get`,
//! `.of`, `.contents`, `.summary`. All of it from the picture, none of it
//! from a table.

mod contents;
pub(crate) mod hangs;
mod list;
mod of;
mod one;
mod page;
mod summary;

use nocturne_app::{App, AppBuilder};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Basis, LookedAt, PlaceKind};
use nocturne_cabling::op::Right;
use serde::Serialize;

use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::View;

pub use contents::{ContentsParams, ThingRow, at_in_words};
pub use list::{PlaceList, PlaceRow, Tally};
pub use of::{OfParams, OfRow, PlaceOf, written_place};
pub use one::{Held, HeldContact, PlacePage};
pub use page::{Page, Rows};
pub use summary::{SummaryParams, SummaryRow};

/// It answers questions about places through `where_is` and `look_up_places`,
/// which come with the search.
const NOT_YET: Assistant =
    Assistant::Never("the assistant asks where something is and does not page through lists");

pub fn init(builder: &mut AppBuilder) {
    let mark = |method: &'static str, reach: Reach, refs: &'static [&'static str]| Mark {
        method,
        takes: Takes::One(Right::See),
        reach,
        refs,
        assistant: NOT_YET,
    };
    out::add(
        builder,
        mark("places.list", Reach::Narrow, &[]),
        |app: App, _: Caller, _: Nothing| async move { list::list(&app) },
    );
    out::add(
        builder,
        mark("places.get", Reach::Thing, &["ref"]),
        |app: App, _: Caller, params: one::GetParams| async move { one::get(&app, &params) },
    );
    out::add(
        builder,
        mark("places.of", Reach::Narrow, &["refs[]", "device_ids[]"]),
        |app: App, _: Caller, params: OfParams| async move { of::of(&app, &params) },
    );
    out::add(
        builder,
        mark("places.contents", Reach::Thing, &["ref"]),
        |app: App, _: Caller, params: ContentsParams| async move { contents::contents(&app, &params) },
    );
    out::add(
        builder,
        mark("places.summary", Reach::Narrow, &["in"]),
        |app: App, _: Caller, params: SummaryParams| async move { summary::summary(&app, &params) },
    );
}

/// No parameters, sent as `{}` or not at all.
#[derive(Clone, Copy, Debug, Default)]
struct Nothing;

impl<'de> serde::Deserialize<'de> for Nothing {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Nothing, D::Error> {
        match serde_json::Value::deserialize(deserializer)? {
            serde_json::Value::Null => Ok(Nothing),
            serde_json::Value::Object(fields) if fields.is_empty() => Ok(Nothing),
            _ => Err(serde::de::Error::custom("this method takes no parameters")),
        }
    }
}

/// One step of the way down to something.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PathPart {
    pub id: String,
    #[serde(rename = "ref")]
    pub of: Ref,
    pub kind: PlaceKind,
    pub name: String,
}

impl PathPart {
    pub fn of(view: &View<'_>, of: &Ref) -> Option<PathPart> {
        let place = view.place(of)?;
        Some(PathPart {
            id: of.id().to_owned(),
            of: of.clone(),
            kind: place.kind,
            name: place.rec.name.clone(),
        })
    }
}

/// The way down to it from the top, without itself.
pub fn path_to(view: &View<'_>, of: &Ref) -> Vec<PathPart> {
    view.path(of)
        .iter()
        .filter_map(|at| PathPart::of(view, at))
        .collect()
}

/// Who says that there is such a thing.
pub fn basis_of(view: &View<'_>, of: &Ref) -> Basis {
    match view.records.row(of) {
        Some(row) => {
            let src = row.body.src();
            Basis::Written {
                at: src.at,
                by: src.by.name.clone(),
                how: src.how,
                checked: row.body.checked().map(|checked| LookedAt {
                    at: checked.at,
                    by: checked.by.name.clone(),
                }),
            }
        }
        // A port of a thing is there because the thing has it.
        None if of.is(RefKind::Port) && view.device(of).is_none() => Basis::Follows {
            because: format!(
                "{} has it",
                of.gear_of_port()
                    .map_or_else(|| "a thing".into(), |gear| view.name(&gear))
            ),
        },
        None => Basis::Follows {
            because: "it is in the inventory".into(),
        },
    }
}
