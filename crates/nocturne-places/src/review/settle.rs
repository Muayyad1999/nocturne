//! `review.settle`: somebody says which is right.
//!
//! It ends in the door like all writing: one step, with its history, its Undo
//! and its line in the audit trail.

use nocturne_app::{App, AppError, AppResult, util};
use nocturne_cabling::ident::{Ref, RefKind};
use nocturne_cabling::model::Decide;
use nocturne_cabling::op::{DecideOn, Op, SettleOp};
use serde::Deserialize;

use super::find::{self, Found};
use crate::door::{self, Applied, Item, Request};
use crate::ops::counted;
use crate::out::Caller;
use crate::picture;

/// So many at once; more are shown first.
const AT_ONCE: usize = 20;
/// And no more than this, shown or not.
const MOST: usize = 500;
const A_DAY: i64 = 86_400_000;
/// Nothing is out of sight for longer.
const LONGEST: i64 = 366 * A_DAY;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum What {
    /// Write what the other side says, by one of the offers.
    Take,
    /// It is as written. Asked again when the other side says something new.
    Keep,
    /// Not now, for a reason.
    Ignore,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SettleParams {
    keys: Vec<String>,
    #[serde(rename = "do")]
    does: What,
    /// The number of the offer taken; else the first of each.
    #[serde(default)]
    story: Option<usize>,
    #[serde(default)]
    why: Option<String>,
    #[serde(default)]
    until: Option<i64>,
    #[serde(default)]
    dry_run: bool,
    /// Of the preview somebody looked at.
    #[serde(default)]
    hash: Option<String>,
}

pub(super) async fn settle(app: &App, caller: &Caller, params: SettleParams) -> AppResult<Applied> {
    let mut keys: Vec<String> = Vec::new();
    for key in &params.keys {
        if !keys.contains(key) {
            keys.push(key.clone());
        }
    }
    if keys.is_empty() {
        return Err(AppError::invalid("Send the `keys` of what is settled"));
    }
    if keys.len() > MOST {
        return Err(AppError::invalid(format!(
            "{} at once are too many to look at; {MOST} is the most",
            keys.len()
        )));
    }
    if keys.len() > AT_ONCE && !params.dry_run && params.hash.is_none() {
        return Err(AppError::invalid(format!(
            "{} are settled at once, so look at what that writes first: ask with `dry_run`, and \
             send the `hash` it answers with",
            keys.len()
        )));
    }
    let found = {
        let picture = picture::now(app)?;
        let view = picture.view();
        let mut all = find::all(&view);
        let mut of = Vec::new();
        let mut missing = Vec::new();
        for key in &keys {
            match all.iter().position(|found| found.key == *key) {
                Some(at) => of.push(all.swap_remove(at)),
                None => missing.push(key.clone()),
            }
        }
        if !missing.is_empty() {
            return Err(super::settled_already(&missing));
        }
        of
    };
    let mut request = Request {
        title: Some(title(params.does, &found)),
        dry_run: params.dry_run,
        hash: params.hash.clone(),
        ..Request::default()
    };
    if params.does == What::Take {
        for one in &found {
            take(one, params.story, &mut request)?;
        }
    } else {
        decide(&params, &keys, &mut request)?;
    }
    door::apply(app, caller, request).await
}

fn title(does: What, found: &[Found]) -> String {
    let what = match found {
        [one] => one.text.trim_end_matches('.').to_owned(),
        _ => counted(found.len(), "difference"),
    };
    match does {
        What::Take => format!("Put right: {what}"),
        What::Keep => format!("Kept as written: {what}"),
        What::Ignore => format!("Not now: {what}"),
    }
}

fn take(found: &Found, story: Option<usize>, request: &mut Request) -> AppResult<()> {
    let Some(first) = found.stories.first() else {
        return Err(AppError::invalid(format!(
            "{} Nothing can be written for it by itself: open what it is about, or keep it.",
            found.text
        )));
    };
    let story = match story {
        None => first,
        Some(at) => found.stories.get(at).ok_or_else(|| {
            AppError::invalid(format!(
                "{} There is no offer {at} for it, only {}.",
                found.text,
                counted(found.stories.len(), "offer")
            ))
        })?,
    };
    request
        .items
        .extend(story.ops.iter().cloned().map(Item::from));
    request.site_over.extend(story.over.iter().cloned());
    Ok(())
}

fn decide(params: &SettleParams, keys: &[String], request: &mut Request) -> AppResult<()> {
    let now = util::now_ms();
    let why = params
        .why
        .as_deref()
        .map(str::trim)
        .filter(|why| !why.is_empty());
    let does = match params.does {
        What::Ignore => Decide::Ignore,
        What::Keep | What::Take => Decide::Keep,
    };
    if does == Decide::Ignore && why.is_none() {
        return Err(AppError::invalid(
            "Say why it is not looked at now, for whoever finds it later",
        ));
    }
    if does == Decide::Keep && params.until.is_some() {
        return Err(AppError::invalid(
            "What is kept rests until something changes, and not until a day: say `ignore`",
        ));
    }
    if let Some(until) = params.until {
        if until <= now {
            return Err(AppError::invalid("That day is over already"));
        }
        if until > now + LONGEST {
            return Err(AppError::invalid("A year is the longest"));
        }
    }
    request.items.extend(keys.iter().map(|key| {
        Item::from(Op::Settle(SettleOp::Decide(DecideOn {
            key: key.clone(),
            does,
            why: why.map(str::to_owned),
            until: params.until,
        })))
    }));
    debug_assert!(
        keys.iter()
            .all(|key| Ref::parse(&format!("{}:{key}", RefKind::Decision.word())).is_some())
    );
    Ok(())
}
