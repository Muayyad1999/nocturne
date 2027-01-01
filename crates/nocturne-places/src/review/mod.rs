//! What the record and everybody else say differently, and what becomes of it:
//! `review.*`.
//!
//! This version compares the record with the inventory. What ports and cables
//! contradict comes with them, and so do proposals: until then there are none,
//! and the count says so.
//!
//! Only the real network is looked at. What somebody builds in a lab is there
//! to be wrong.

mod find;
mod follow;
mod settle;
mod words;

use std::collections::BTreeMap;

use nocturne_app::{App, AppBuilder, AppError, AppResult, util};
use nocturne_cabling::ident::{Names, Ref, RefKind};
use nocturne_cabling::model::{Basis, Body, Decide};
use nocturne_cabling::op::{Op, Right};
use serde::{Deserialize, Serialize};

use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::{self, View};
use crate::tree::{Page, Rows};
use find::Found;

const NOT_BUILT: &str = "it comes with the tool that looks things up, which is not built yet";

/// What kind of difference it is, in the order somebody works through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    /// The place somebody wrote and the Site in the inventory name two places.
    SiteDiffers,
    /// There is a record of a device that is no longer in the inventory.
    DeviceGone,
    /// Two things have one name.
    SameName,
    /// The inventory has a Site, and no place is called so.
    SiteWithoutBuilding,
}

impl Word {
    pub const fn word(self) -> &'static str {
        match self {
            Word::SiteDiffers => "site_differs",
            Word::DeviceGone => "device_gone",
            Word::SameName => "same_name",
            Word::SiteWithoutBuilding => "site_without_building",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Which {
    /// Waiting for somebody.
    #[default]
    Open,
    /// Kept as written, or not wanted for a while.
    Resting,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ReviewParams {
    /// Only these kinds.
    words: Option<Vec<Word>>,
    /// What nobody has written yet instead of what is contradicted.
    proposals: bool,
    /// Only what is about things at this place or under it.
    #[serde(rename = "in")]
    inside: Option<String>,
    state: Which,
    limit: Option<usize>,
    cursor: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Nothing {}

/// What a finding is about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Named {
    #[serde(rename = "ref")]
    pub of: Ref,
    pub name: String,
}

/// What one side says, and how it is known.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Says {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis: Option<Basis>,
}

/// Who is probably right: said, and never acted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Leans {
    Written,
    Seen,
    CannotTell,
}

/// One way to put it right; its number is the `story` of `review.settle`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Offer {
    pub label: String,
    /// What it would write. Empty where only the inventory's Site changes.
    pub ops: Vec<Op>,
}

/// Why it waits for nobody.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Resting {
    #[serde(rename = "do")]
    pub does: Decide,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// Missing: until what it rests on changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    pub by: String,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    /// The same as long as both sides say the same.
    pub key: String,
    pub word: Word,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<Ref>,
    pub refs: Vec<Named>,
    /// How many things it is about, where `refs` names only the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written: Option<Says>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seen: Option<Says>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leans: Option<Leans>,
    /// No longer than since then.
    pub since: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub story: Option<String>,
    pub offers: Vec<Offer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rests: Option<Resting>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Summary {
    pub findings: usize,
    pub proposals: usize,
    /// Findings by their kind; a kind without any is not there.
    pub words: BTreeMap<&'static str, usize>,
}

pub fn init(builder: &mut AppBuilder) {
    let asks = |method, refs| Mark {
        method,
        takes: Takes::One(Right::See),
        reach: Reach::Narrow,
        refs,
        assistant: Assistant::Never(NOT_BUILT),
    };
    out::add(
        builder,
        asks("review.list", &["in"]),
        |app: App, _: Caller, params: ReviewParams| async move { list(&app, &params) },
    );
    out::add(
        builder,
        asks("review.summary", &[]),
        |app: App, _: Caller, _: Nothing| async move { summary(&app) },
    );
    out::add(
        builder,
        Mark {
            method: "review.settle",
            takes: Takes::One(Right::Document),
            reach: Reach::Thing,
            refs: &[],
            assistant: Assistant::Never("a person decides which of two is right"),
        },
        |app: App, caller: Caller, params: settle::SettleParams| async move {
            settle::settle(&app, &caller, params).await
        },
    );
    follow::init(builder);
}

/// What somebody decided about it, while that holds.
fn resting(view: &View<'_>, key: &str, now: i64) -> Option<Resting> {
    let of = Ref::parse(&format!("{}:{key}", RefKind::Decision.word()))?;
    let row = view.records.row(&of)?;
    let Body::Decision(decision) = &row.body else {
        return None;
    };
    let holds = decision.does != Decide::NotThat && decision.until.is_none_or(|until| until > now);
    holds.then(|| Resting {
        does: decision.does,
        why: decision.why.clone(),
        until: decision.until,
        by: decision.src.by.name.clone(),
        at: decision.src.at,
    })
}

fn list(app: &App, params: &ReviewParams) -> AppResult<Rows<Finding>> {
    let page = Page::of(params.limit, params.cursor.as_deref())?;
    let picture = picture::now(app)?;
    let view = picture.view();
    let inside = params
        .inside
        .as_deref()
        .map(|text| crate::ops::one_named(&view, text, &[RefKind::Place]))
        .transpose()
        .map_err(|problem| crate::ops::refused(&problem))?;
    if params.proposals {
        return Ok(Rows::all(Vec::new()));
    }
    let now = util::now_ms();
    let mut all: Vec<(Found, Option<Resting>)> = Vec::new();
    for found in find::all(&view) {
        let wanted = params
            .words
            .as_ref()
            .is_none_or(|words| words.contains(&found.word));
        let is_there = inside.as_ref().is_none_or(|inside| {
            found
                .about
                .iter()
                .any(|of| view.above(of).contains(inside) || of == inside)
        });
        let rests = resting(&view, &found.key, now);
        if wanted && is_there && rests.is_some() == (params.state == Which::Resting) {
            all.push((found, rests));
        }
    }
    let (rows, next) = page.cut(&all, |(found, _)| found.key.clone());
    Ok(Rows {
        total: all.len(),
        next,
        rows: rows
            .iter()
            .map(|(found, rests)| found.shown(&view, rests.clone()))
            .collect(),
    })
}

fn summary(app: &App) -> AppResult<Summary> {
    let picture = picture::now(app)?;
    let view = picture.view();
    let now = util::now_ms();
    let mut words = BTreeMap::new();
    for found in find::all(&view) {
        if resting(&view, &found.key, now).is_none() {
            *words.entry(found.word.word()).or_default() += 1;
        }
    }
    Ok(Summary {
        findings: words.values().sum(),
        proposals: 0,
        words,
    })
}

/// Nobody here has a finding of that key.
fn settled_already(keys: &[String]) -> AppError {
    let text = if keys.len() == 1 {
        "This is settled already, or something changed since the list was read. Read it again."
    } else {
        "Some of these are settled already, or something changed since the list was read. Read it \
         again."
    };
    AppError::conflict(text).with_details(serde_json::json!({ "keys": keys }))
}
