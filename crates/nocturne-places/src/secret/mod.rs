//! What people type and Nocturne never uses itself: door codes, PINs, the
//! visitors' Wi-Fi. Several for a place, a thing or a device, each with a
//! name; the texts lie in the vault. `places.secret.set`, `.names`, `.show`.
//!
//! A record says only that there is one, what it is called and who wrote it
//! when ([`nocturne_cabling::model::Secret`]). The text is in the vault under
//! `places:<ref>:<name>`, and this module is the only one that knows it: it
//! goes in with a step, moves with a merge, goes with what it belongs to, and
//! comes out through `places.secret.show` alone.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use nocturne_app::util::now_ms;
use nocturne_app::vault::VaultState;
use nocturne_app::{App, AppBuilder, AppError, AppResult};
use nocturne_cabling::escape;
use nocturne_cabling::ident::{Names, Ref, RefKind, same_name};
use nocturne_cabling::model::{
    Body, DOOR_CODE, Gear, MAX_SECRET_NAME, MAX_SECRETS, Rec, Row, Secret, Who,
};
use nocturne_cabling::op::{Right, Said};
use nocturne_cabling::read::InVault;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::door::{Applied, Inner, Named, inner};
use crate::ops::{Moment, SecretMove, not_there, one_named, refused};
use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::{self, Change, Draft, View};
use crate::tree::Rows;

/// How long a text stays on a screen.
const SHOWN_MS: i64 = 30_000;
/// A code, a password, a sentence for the guard. Not a document.
const MAX_TEXT: usize = 1_000;

const NEVER: Assistant = Assistant::Never("a door code or a password is for people only");

pub fn init(builder: &mut AppBuilder) {
    out::add(
        builder,
        Mark {
            method: "places.secret.set",
            takes: Takes::One(Right::Document),
            reach: Reach::Thing,
            refs: &["ref"],
            assistant: NEVER,
        },
        |app: App, caller: Caller, params: SetParams| async move { set(&app, &caller, params).await },
    );
    out::add(
        builder,
        Mark {
            method: "places.secret.names",
            takes: Takes::One(Right::See),
            reach: Reach::Thing,
            refs: &["ref"],
            assistant: NEVER,
        },
        |app: App, _: Caller, params: NamesParams| async move { names(&app, &params) },
    );
    out::add(
        builder,
        Mark {
            method: "places.secret.show",
            takes: Takes::One(Right::Field),
            reach: Reach::Thing,
            refs: &["ref"],
            assistant: NEVER,
        },
        |app: App, _: Caller, params: ShowParams| async move { show(&app, &params) },
    );
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetParams {
    #[serde(rename = "ref")]
    of: Said,
    #[serde(default)]
    name: Option<String>,
    /// Has to be said: `null` takes it away, and a parameter that was
    /// forgotten must not.
    #[serde(deserialize_with = "a_text_or_null")]
    text: Option<Zeroizing<String>>,
    #[serde(default)]
    wifi: Option<bool>,
}

fn a_text_or_null<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Zeroizing<String>>, D::Error> {
    // What serde says of a value that does not fit has the value in it, and a
    // PIN that came as a number would stand in the answer and in the log.
    match Value::deserialize(deserializer)? {
        Value::Null => Ok(None),
        Value::String(text) => Ok(Some(Zeroizing::new(text))),
        _ => Err(serde::de::Error::custom(
            "`text` is sent as text, in quotation marks, or as `null`",
        )),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamesParams {
    #[serde(rename = "ref")]
    of: Said,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShowParams {
    #[serde(rename = "ref")]
    of: Said,
    #[serde(default)]
    name: Option<String>,
}

/// One that there is. Never the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SecretName {
    pub name: String,
    pub wifi: bool,
    pub changed_at: i64,
    pub by: Who,
    /// The place above that it is of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<Named>,
}

#[derive(Serialize)]
struct Shown {
    text: String,
    hide_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    of: Option<Named>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scan: Option<String>,
}

const WHOSE: &[RefKind] = &[RefKind::Place, RefKind::Gear];

fn whose(view: &View<'_>, said: &Said) -> AppResult<Ref> {
    one_named(view, said.as_str(), WHOSE).map_err(|problem| refused(&problem))
}

/// What it is called, as somebody typed it.
fn a_name(name: Option<&str>) -> AppResult<String> {
    let name = name.map_or(DOOR_CODE, str::trim);
    if name.is_empty()
        || name.chars().count() > MAX_SECRET_NAME
        || name.contains(|ch: char| ch.is_control())
    {
        return Err(AppError::invalid(format!(
            "What it is called has 1 to {MAX_SECRET_NAME} characters, in one line"
        )));
    }
    Ok(name.to_owned())
}

fn rec<'a>(view: &View<'a>, of: &Ref) -> Option<&'a Rec> {
    view.records.row(of).and_then(|row| row.body.rec())
}

async fn set(app: &App, caller: &Caller, params: SetParams) -> AppResult<Applied> {
    let called = a_name(params.name.as_deref())?;
    if let Some(text) = &params.text {
        if text.trim().is_empty() {
            return Err(AppError::invalid(
                "The text is empty. To take it away, send `null`",
            ));
        }
        if text.chars().count() > MAX_TEXT {
            return Err(AppError::invalid(format!(
                "The text has more than {MAX_TEXT} characters"
            )));
        }
        if app.vault().state() == VaultState::Locked {
            return Err(locked());
        }
    }
    let (applied, _) = inner(app, caller, |draft: &mut Draft, moment| {
        let of = whose(&draft.view(), &params.of)?;
        let mut body = match draft.view().records.row(&of) {
            Some(row) => row.body.clone(),
            // The first thing written about a device of the inventory.
            None => Body::Gear(Gear::default()),
        };
        let holder = draft.view().name(&of);
        let Some(rec) = body.rec_mut() else {
            return Err(AppError::invalid(format!("{holder} keeps no codes")));
        };
        let (did, name, for_good) = match &params.text {
            Some(_) => {
                let (name, was_there) = write_down(rec, &called, params.wifi, moment)
                    .ok_or_else(|| AppError::invalid(too_many(&holder)))?;
                (if was_there { "Changed" } else { "Set" }, name, was_there)
            }
            None => {
                let there = rec
                    .secrets
                    .iter()
                    .position(|secret| same_name(&secret.name, &called))
                    .ok_or_else(|| not_there(format!("{holder} has nothing called “{called}”")))?;
                ("Took away", rec.secrets.remove(there).name, true)
            }
        };
        let blank =
            matches!(&body, Body::Gear(gear) if of.device_id().is_some() && gear.is_blank());
        if blank {
            draft.remove(&of);
        } else {
            draft.write(&of, body);
        }
        let texts = params
            .text
            .iter()
            .map(|text| Text {
                of: of.clone(),
                key: key(&of, &name),
                text: text.clone(),
            })
            .collect();
        Ok(Inner {
            title: format!("{did} “{name}” of {holder}"),
            for_good: for_good.then(|| "What stood there before is gone for good".into()),
            texts,
        })
    })
    .await?;
    Ok(applied)
}

/// That there is one, and who wrote it when. Answers with what it is called
/// there, and whether it was there before; with nothing where there are as
/// many as may be.
fn write_down(
    rec: &mut Rec,
    called: &str,
    wifi: Option<bool>,
    moment: &Moment,
) -> Option<(String, bool)> {
    if let Some(secret) = rec
        .secrets
        .iter_mut()
        .find(|secret| same_name(&secret.name, called))
    {
        // Two within one millisecond are two all the same: with one time the
        // record would say what it said, and that is no step.
        secret.changed_at = moment.at.max(secret.changed_at + 1);
        secret.by = moment.who.clone();
        secret.wifi = wifi.unwrap_or(secret.wifi);
        return Some((secret.name.clone(), true));
    }
    if rec.secrets.len() >= MAX_SECRETS {
        return None;
    }
    rec.secrets.push(Secret {
        name: called.to_owned(),
        wifi: wifi.unwrap_or_default(),
        changed_at: moment.at,
        by: moment.who.clone(),
    });
    Some((called.to_owned(), false))
}

fn too_many(holder: &str) -> String {
    format!("{holder} has {MAX_SECRETS} of them already, and that is the most")
}

/// Of a text from a list whether it is short enough for a code.
pub(crate) fn fits(text: &str) -> AppResult<InVault> {
    Ok(if text.chars().count() > MAX_TEXT {
        InVault::Cannot(format!("It has more than {MAX_TEXT} characters."))
    } else {
        InVault::Goes
    })
}

/// What the vault says of a text from a list that is to go beside a record
/// which is there.
pub(crate) fn would_go(
    app: &App,
    view: &View<'_>,
    of: &Ref,
    name: &str,
    text: &str,
) -> AppResult<InVault> {
    let (InVault::Goes, Some(rec)) = (fits(text)?, rec(view, of)) else {
        return fits(text);
    };
    let there = rec
        .secrets
        .iter()
        .find(|secret| same_name(&secret.name, name));
    Ok(match there {
        None if rec.secrets.len() >= MAX_SECRETS => {
            InVault::Cannot(format!("{}.", too_many(&view.name(of))))
        }
        None => InVault::Goes,
        // What is behind a lock is not known, so it is not called the same.
        Some(_) if app.vault().state() == VaultState::Locked => InVault::Other,
        Some(secret) => match app.vault().get(&key(of, &secret.name))? {
            Some(there) if *there == text => InVault::Same,
            _ => InVault::Other,
        },
    })
}

/// Put a text from a list beside a record of a step that is being made.
pub(crate) fn from_a_list(
    draft: &mut Draft,
    moment: &Moment,
    of: &Ref,
    name: &str,
    text: &str,
) -> AppResult<Text> {
    let mut body = match draft.view().records.row(of) {
        Some(row) => row.body.clone(),
        None => Body::Gear(Gear::default()),
    };
    let holder = draft.view().name(of);
    let Some(rec) = body.rec_mut() else {
        return Err(AppError::invalid(format!("{holder} keeps no codes")));
    };
    let (name, _) =
        write_down(rec, name, None, moment).ok_or_else(|| AppError::invalid(too_many(&holder)))?;
    draft.write(of, body);
    Ok(Text {
        of: of.clone(),
        key: key(of, &name),
        text: Zeroizing::new(text.to_owned()),
    })
}

/// Its own, and for a place those of the places above it: whoever stands at
/// the closet had to get into the building.
fn names(app: &App, params: &NamesParams) -> AppResult<Rows<SecretName>> {
    let picture = picture::now(app)?;
    let view = picture.view();
    let of = whose(&view, &params.of)?;
    let mut rows = Vec::new();
    for (at, above) in chain(&view, &of) {
        let secrets = rec(&view, &at).map(|rec| rec.secrets.as_slice());
        rows.extend(secrets.into_iter().flatten().map(|secret| SecretName {
            name: secret.name.clone(),
            wifi: secret.wifi,
            changed_at: secret.changed_at,
            by: secret.by.clone(),
            of: above.then(|| Named::of(&view, &at)),
        }));
    }
    Ok(Rows::all(rows))
}

/// Where to look for one: at itself, and for a place at those above it, the
/// nearest first.
fn chain(view: &View<'_>, of: &Ref) -> Vec<(Ref, bool)> {
    let mut chain = vec![(of.clone(), false)];
    if of.is(RefKind::Place) {
        chain.extend(view.above(of).into_iter().map(|at| (at, true)));
    }
    chain
}

fn show(app: &App, params: &ShowParams) -> AppResult<Shown> {
    let called = a_name(params.name.as_deref())?;
    let picture = picture::now(app)?;
    let view = picture.view();
    let of = whose(&view, &params.of)?;
    let holder = view.name(&of);
    let found = chain(&view, &of).into_iter().find_map(|(at, above)| {
        let secrets = &rec(&view, &at)?.secrets;
        let secret = secrets
            .iter()
            .find(|secret| same_name(&secret.name, &called))?;
        Some((at, above, secret))
    });
    let Some((at, above, secret)) = found else {
        return Err(not_there(format!("{holder} has nothing called “{called}”")));
    };
    if app.vault().state() == VaultState::Locked {
        return Err(locked());
    }
    let text = app.vault().get(&key(&at, &secret.name))?.ok_or_else(|| {
        not_there(format!(
            "The text of “{}” of {} is not in the vault any more. Write it again",
            secret.name,
            view.name(&at)
        ))
    })?;
    // Written down before the text leaves, so nobody who got it is missing.
    app.audit(
        "places.secret.show",
        at.device_id(),
        format!("Showed “{}” of {}", secret.name, view.name(&at)),
        json!({"ref": at, "name": secret.name, "asked_at": of}),
    );
    Ok(Shown {
        scan: secret.wifi.then(|| escape::wifi(&secret.name, &text)),
        text: text.to_string(),
        hide_at: now_ms() + SHOWN_MS,
        of: above.then(|| Named::of(&view, &at)),
    })
}

fn locked() -> AppError {
    AppError::unavailable("The vault is locked, and codes and passwords are in it. Unlock it first")
}

// ---------------------------------------------------------------- the vault

fn key(of: &Ref, name: &str) -> String {
    format!("places:{of}:{name}")
}

/// A text on its way into the vault. Never printed: it has no `Debug`.
pub(crate) struct Text {
    of: Ref,
    key: String,
    text: Zeroizing<String>,
}

/// Everything a step does to the vault.
#[derive(Default)]
pub(crate) struct Texts {
    into: Vec<Text>,
    out_of: BTreeSet<String>,
}

impl Texts {
    /// The texts are read here, before anything is written: a vault that is
    /// locked stops a merge and does not lose a door code.
    pub fn of(
        app: &App,
        new: Vec<Text>,
        moves: &[SecretMove],
        changes: &[Change],
    ) -> AppResult<Texts> {
        let mut texts = Texts {
            into: new,
            out_of: BTreeSet::new(),
        };
        if !moves.is_empty() && app.vault().state() == VaultState::Locked {
            return Err(locked());
        }
        for step in moves {
            let from = key(&step.from, &step.from_name);
            // Two merges in one list: what the second hands on may be what
            // the first is only bringing.
            let on_its_way = texts.into.iter().position(|text| text.key == from);
            let text = match on_its_way {
                Some(at) => Some(texts.into.swap_remove(at).text),
                None => app.vault().get(&from)?,
            };
            if let Some(text) = text {
                let to = key(&step.to, &step.to_name);
                texts.into.retain(|other| other.key != to);
                texts.into.push(Text {
                    of: step.to.clone(),
                    key: to,
                    text,
                });
            }
            texts.out_of.insert(from);
        }
        // What the records name when the step is done.
        let mut named: BTreeMap<&Ref, BTreeSet<String>> = BTreeMap::new();
        for change in changes {
            let of = |row: &Option<Arc<Row>>| {
                row.as_ref()
                    .and_then(|row| row.body.rec())
                    .map(|rec| {
                        rec.secrets
                            .iter()
                            .map(|secret| key(&change.of, &secret.name))
                            .collect::<BTreeSet<String>>()
                    })
                    .unwrap_or_default()
            };
            let after = of(&change.after);
            texts
                .out_of
                .extend(of(&change.before).difference(&after).cloned());
            named.insert(&change.of, after);
        }
        // The place it was brought to may be gone again at the end of the
        // list, and then nobody would ever find it there.
        texts.into.retain(|text| {
            named
                .get(&text.of)
                .is_none_or(|named| named.contains(&text.key))
        });
        for text in &texts.into {
            texts.out_of.remove(&text.key);
        }
        Ok(texts)
    }

    /// Before the records are written, so that none names a text that is not
    /// there. Answers with what to put back if they are not written after all.
    pub fn put(&self, app: &App) -> AppResult<Vec<(String, Option<Zeroizing<String>>)>> {
        let mut was = Vec::new();
        for text in &self.into {
            let old = match app.vault().get(&text.key) {
                Ok(old) => old,
                // It is there and nobody can read it: what is written now is
                // what repairs that, and there is nothing to put back.
                Err(err)
                    if app.vault().state() != VaultState::Locked
                        && app.vault().exists(&text.key)? =>
                {
                    tracing::warn!("a text of places is written over unread: {err}");
                    None
                }
                Err(err) => return Err(err),
            };
            if let Err(err) = app.vault().put(&text.key, &text.text) {
                Texts::take_back(app, was);
                return Err(err);
            }
            was.push((text.key.clone(), old));
        }
        Ok(was)
    }

    pub fn take_back(app: &App, was: Vec<(String, Option<Zeroizing<String>>)>) {
        for (key, old) in was {
            let done = match old {
                Some(old) => app.vault().put(&key, &old),
                None => app.vault().delete(&key),
            };
            if let Err(err) = done {
                tracing::error!("the vault keeps a text of a step that failed: {err}");
            }
        }
    }

    /// Afterwards: what no record names any more.
    pub fn clear(&self, app: &App) {
        for key in &self.out_of {
            if let Err(err) = app.vault().delete(key) {
                tracing::error!("a text that no record names stays in the vault: {err}");
            }
        }
    }
}
