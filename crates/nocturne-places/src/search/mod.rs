//! One box for everything: `places.search`.
//!
//! Names come first, and the answer stands in the line: where the thing is,
//! or what the cable connects. What others know besides (the map, IPAM) gets a
//! moment; whoever did not answer in it is named, and the next letter somebody
//! types finds the answer ready.

mod lines;

use std::collections::HashMap;
use std::time::Duration;

use nocturne_app::{App, AppBuilder, AppError, AppResult, util};
use nocturne_cabling::ident::{By, InOrder, Names, Ref, RefKind, fold, in_order, mac};
use nocturne_cabling::model::{GearKind, GearState, PlaceKind, Tone};
use nocturne_cabling::op::Right;
use serde::{Deserialize, Serialize};

use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::{self, NameOf, Picture, View};
use crate::r#where::{PlaceAt, kind_of};

/// So many hits, and no more: whoever gets more types another letter.
const MOST: usize = 100;
const USUAL: usize = 20;
/// The first of them get the whole answer, the others what is written.
const ANSWERED: usize = 5;
/// So long others may take.
const PATIENCE: Duration = Duration::from_millis(60);

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchParams {
    pub q: String,
    /// `place`, `gear`, `cable`, `contact`, or what a thing or a place is:
    /// `camera`, `closet`.
    pub kinds: Option<Vec<String>>,
    /// Only what is at this place or under it.
    #[serde(rename = "in")]
    pub inside: Option<String>,
    /// What is close to this comes first, among equals.
    pub near: Option<String>,
    pub limit: Option<usize>,
}

/// By what it was found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Matched {
    /// `name`, `old name`, `MAC address`, …
    pub by: String,
    pub text: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    /// Missing for an address that nobody wrote a thing for.
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub of: Option<Ref>,
    /// What it is: `camera`, `closet`, `cable`, `contact`; `address` for what
    /// only has one.
    pub kind: String,
    pub title: String,
    /// Where it is, in a line.
    pub line: String,
    pub tone: Tone,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<PlaceAt>,
    pub matched: Matched,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub offers: Vec<crate::r#where::Offer>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hits {
    pub hits: Vec<Hit>,
    /// Who did not answer in time, or is not there to ask: `map`, `ipam`.
    pub partial: Vec<&'static str>,
}

pub fn init(builder: &mut AppBuilder) {
    out::add(
        builder,
        Mark {
            method: "places.search",
            takes: Takes::One(Right::See),
            reach: Reach::Narrow,
            refs: &["in", "near"],
            assistant: Assistant::Never(
                "it comes with the tool that looks things up, which is not built yet",
            ),
        },
        |app: App, _: Caller, params: SearchParams| async move { search(&app, &params).await },
    );
}

/// How well a name fits, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    Whole,
    Begins,
    /// A word in it begins so: `gate` in "Camera Gate 3".
    Word,
    Within,
}

/// What somebody typed, ready to be compared.
struct Typed {
    keys: Vec<String>,
    /// The digits of a part of a network card's address.
    digits: Option<String>,
    /// As it was typed, in small letters, for where a word begins.
    small: String,
}

impl Typed {
    fn of(text: &str) -> Typed {
        let small = text.trim().to_lowercase();
        let bare: String = small
            .chars()
            .filter(|ch| !matches!(ch, ':' | '-' | '.'))
            .collect();
        let digits =
            (bare.len() >= 4 && bare.chars().all(|ch| ch.is_ascii_hexdigit())).then_some(bare);
        Typed {
            keys: fold(text)
                .keys()
                .filter(|key| !key.is_empty())
                .map(str::to_owned)
                .collect(),
            digits,
            small,
        }
    }

    fn fits(&self, name: &NameOf) -> Option<Fit> {
        if name.by == By::Mac {
            let digits = self.digits.as_deref()?;
            return name.keys().find_map(|key| {
                if key == digits {
                    Some(Fit::Whole)
                } else if key.ends_with(digits) || key.starts_with(digits) {
                    Some(Fit::Begins)
                } else {
                    key.contains(digits).then_some(Fit::Within)
                }
            });
        }
        let mut best = None;
        for own in name.keys() {
            for key in &self.keys {
                let fit = if own == key {
                    Fit::Whole
                } else if own.starts_with(key.as_str()) {
                    Fit::Begins
                } else if own.contains(key.as_str()) {
                    Fit::Within
                } else {
                    continue;
                };
                best = Some(best.map_or(fit, |best: Fit| best.min(fit)));
            }
        }
        if best == Some(Fit::Within) && self.begins_a_word(&name.text) {
            best = Some(Fit::Word);
        }
        best
    }

    fn begins_a_word(&self, text: &str) -> bool {
        let text = text.to_lowercase();
        text.match_indices(&self.small).any(|(at, _)| {
            at == 0
                || text[..at]
                    .chars()
                    .next_back()
                    .is_some_and(|before| !before.is_alphanumeric())
        })
    }
}

/// Which of somebody's names is shown as the one it was found by.
const fn rank(by: By) -> u8 {
    match by {
        By::Name => 0,
        By::Alias | By::Short => 1,
        By::Number | By::Code => 2,
        By::Old => 3,
        By::Address => 4,
        By::Mac | By::Serial | By::Asset => 5,
    }
}

/// In what order hits stand.
type Order = (Fit, bool, u8, usize, InOrder, Ref);

struct Found {
    of: Ref,
    fit: Fit,
    by: By,
    text: String,
}

/// Every record and every device with a name that fits, by its best one.
fn all_that_fit(view: &View<'_>, typed: &Typed) -> Vec<Found> {
    let mut found: HashMap<Ref, Found> = HashMap::new();
    let mut offer = |of: &Ref, names: &[NameOf]| {
        for name in names {
            let Some(fit) = typed.fits(name) else {
                continue;
            };
            let better = found
                .get(of)
                .is_none_or(|known| (fit, rank(name.by)) < (known.fit, rank(known.by)));
            if better {
                found.insert(
                    of.clone(),
                    Found {
                        of: of.clone(),
                        fit,
                        by: name.by,
                        text: name.text.clone(),
                    },
                );
            }
        }
    };
    for (of, names) in view.records.all_names() {
        offer(of, names);
    }
    for seen in view.readings.devices() {
        let of = view.thing_of(&seen.id);
        // Of a device that is gone, only what somebody wrote is left.
        if seen.gone.is_none() || view.records.knows(&of) {
            offer(&of, seen.names());
        }
    }
    found.into_values().collect()
}

/// Whether it is one of the kinds somebody wants.
fn is_wanted(view: &View<'_>, of: &Ref, kinds: &[String]) -> bool {
    kinds.is_empty()
        || kinds.iter().any(|kind| {
            kind == of.kind().word()
                || kind == "thing" && of.is(RefKind::Gear)
                || *kind == word(view, of)
        })
}

fn word(view: &View<'_>, of: &Ref) -> String {
    match of.kind() {
        RefKind::Place => view
            .place(of)
            .map_or("place", |place| place.kind.word())
            .to_owned(),
        RefKind::Gear => kind_of(view, of).word().to_owned(),
        kind => kind.word().to_owned(),
    }
}

/// The words that can stand in `kinds`.
fn is_a_kind(word: &str) -> bool {
    word == "thing"
        || [
            RefKind::Place,
            RefKind::Gear,
            RefKind::Cable,
            RefKind::Contact,
        ]
        .iter()
        .any(|kind| kind.word() == word)
        || GearKind::from_word(word).is_some()
        || PlaceKind::ALL.iter().any(|kind| kind.word() == word)
}

async fn search(app: &App, params: &SearchParams) -> AppResult<Hits> {
    let q = params.q.trim();
    if q.is_empty() {
        return Err(AppError::invalid("Send `q`, what to look for"));
    }
    if q.len() > 1_000 {
        return Err(AppError::invalid(
            "What to look for has at most 1000 letters",
        ));
    }
    let limit = params.limit.unwrap_or(USUAL).clamp(1, MOST);
    let kinds = params.kinds.clone().unwrap_or_default();
    if let Some(unknown) = kinds.iter().find(|kind| !is_a_kind(kind)) {
        return Err(AppError::invalid(format!(
            "“{unknown}” is no kind of place or thing"
        )));
    }
    let picture = picture::now(app)?;
    let view = picture.view();
    let one = |text: &Option<String>, kinds: &[RefKind]| {
        text.as_deref()
            .map(|text| crate::ops::one_named(&view, text, kinds))
            .transpose()
            .map_err(|problem| crate::ops::refused(&problem))
    };
    let inside = one(&params.inside, &[RefKind::Place])?;
    let near = one(&params.near, &[RefKind::Place, RefKind::Gear])?;
    let found = chosen(
        &view,
        &Typed::of(q),
        &kinds,
        inside.as_ref(),
        near.as_ref(),
        limit,
    );
    let anything = kinds.is_empty() && inside.is_none();
    lines::with_answers(app, &picture, q, found, anything, limit).await
}

fn chosen(
    view: &View<'_>,
    typed: &Typed,
    kinds: &[String],
    inside: Option<&Ref>,
    near: Option<&Ref>,
    limit: usize,
) -> Vec<(Ref, Matched)> {
    if typed.keys.is_empty() && typed.digits.is_none() {
        return Vec::new();
    }
    let around: Vec<Ref> = near
        .map(|near| {
            let mut around = vec![near.clone()];
            around.extend(view.above(near));
            around
        })
        .unwrap_or_default();
    let mut found: Vec<(Order, By, String)> = all_that_fit(view, typed)
        .into_iter()
        .filter(|found| is_wanted(view, &found.of, kinds))
        .filter(|found| {
            inside
                .is_none_or(|inside| found.of == *inside || view.above(&found.of).contains(inside))
        })
        .map(|found| {
            let gone = view
                .gear(&found.of)
                .is_some_and(|gear| gear.state == GearState::Retired)
                || view
                    .device(&found.of)
                    .is_some_and(|device| device.gone.is_some())
                || view.is_closed(&found.of);
            let above = view.above(&found.of);
            // In the same rack, the same closet, the same building, or not.
            let steps = around
                .iter()
                .position(|at| above.contains(at) || found.of == *at)
                .unwrap_or(around.len());
            let order = (
                found.fit,
                gone,
                rank(found.by),
                steps,
                in_order(&view.name(&found.of)),
                found.of,
            );
            (order, found.by, found.text)
        })
        .collect();
    found.sort_by(|one, other| one.0.cmp(&other.0));
    found.truncate(limit);
    found
        .into_iter()
        .map(|((.., of), by, text)| {
            let by = by.word().to_owned();
            (of, Matched { by, text })
        })
        .collect()
}

/// A hit by what is written alone.
fn written(view: &View<'_>, of: Ref, matched: Matched) -> Hit {
    let now = util::now_ms();
    let tone = match of.kind() {
        RefKind::Gear => view.state(&of, now).word.tone(),
        _ => Tone::Quiet,
    };
    let line = match of.kind() {
        RefKind::Place => {
            let path: Vec<String> = view.path(&of).iter().map(|at| view.name(at)).collect();
            if path.is_empty() {
                // Nothing is above it, so that is all there is to say.
                view.place(&of).map_or("", |place| place.kind.a()).into()
            } else {
                path.join(" / ")
            }
        }
        RefKind::Cable => view
            .cable(&of)
            .map(|cable| view.between(cable))
            .unwrap_or_default(),
        RefKind::Contact => "whom to call".into(),
        _ => match view.inside(&of) {
            Some(at) => view.spelled_path(&at),
            None => "without a place".into(),
        },
    };
    Hit {
        kind: word(view, &of),
        title: view.name(&of),
        line,
        tone,
        place: crate::r#where::written_at(view, &of).filter(|_| of.is(RefKind::Gear)),
        matched,
        offers: Vec::new(),
        of: Some(of),
    }
}

/// What was typed is itself an address.
fn is_an_address(q: &str) -> bool {
    mac(q).is_some() || q.parse::<std::net::IpAddr>().is_ok()
}

/// Two spellings of one address.
fn same_address(one: &str, other: &str) -> bool {
    match (mac(one), mac(other)) {
        (Some(one), Some(other)) => one == other,
        (None, None) => {
            let ip = |text: &str| text.trim().parse::<std::net::IpAddr>().ok();
            ip(one).is_some() && ip(one) == ip(other)
        }
        _ => false,
    }
}

fn view_of(picture: &Picture) -> View<'_> {
    picture.view()
}
