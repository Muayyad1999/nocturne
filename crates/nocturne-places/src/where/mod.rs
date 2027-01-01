//! Where is it: `places.where`.
//!
//! A name or an address goes in, and out comes the switch, the port and the
//! building, in one line with every step of the reasoning; or why that cannot
//! be said, and what would change it. Three parts answer:
//!
//! * [`ports`]: of all ports whose switch has learnt the address, which one it
//!   is on. Which ports those are is asked of the map (`locate.host`), one
//!   address at a time; what each port leads to is read from the collected
//!   tables ([`tables`]).
//! * [`wires`]: what somebody wrote that hangs on that port and cannot be
//!   read: a box, a radio link, an access point.
//! * [`judge`]: the word, the sentence, the place, and what would repair it.
//!
//! What is worked out here fills no record and gives nobody a right.

mod answer;
mod judge;
mod look;
mod named;
mod ports;
mod tables;
mod wires;

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nocturne_app::{App, AppBuilder, AppError, AppResult, util};
use nocturne_cabling::ident::{self, By, Known, Miss, Names, Ref, RefKind, Wanted};
use nocturne_cabling::model::GearKind;
use nocturne_cabling::op::Right;
use nocturne_cabling::rules::leads_on;
use serde::Deserialize;

use crate::out::{self, Assistant, Caller, Mark, Reach, Takes};
use crate::picture::{self, Picture, Seen, View};
use crate::settings;

pub use answer::{Answer, NotRead, Offer, PlaceAt, Reading, Where, Word};
use judge::{Judge, Target};
use look::{Located, Look};
use ports::Basis;
pub(crate) use ports::{kind as kind_of, one_line};
use tables::Said;

/// So many at once.
const MOST: usize = 1_000;
/// A question is answered after so long, with whatever is known by then. The
/// map reads its tables once an address, so a long list takes its time the
/// first time and none the next.
const PATIENCE: Duration = Duration::from_secs(8);
/// A server has a card for every purpose, and most of them are in no table.
const CARDS: usize = 8;
/// What a table older than this says is no longer so.
const DAY: i64 = 24 * 60 * 60_000;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WhereParams {
    /// Whatever somebody would type: a name, an IP address, a MAC address.
    pub queries: Vec<String>,
    pub refs: Vec<String>,
    /// In this lab. Without it the real network is meant, and a lab where
    /// nothing else has it.
    pub lab_id: Option<String>,
}

pub fn init(builder: &mut AppBuilder) {
    tables::init(builder);
    out::add(
        builder,
        Mark {
            method: "places.where",
            takes: Takes::One(Right::See),
            reach: Reach::Narrow,
            refs: &["refs[]"],
            assistant: Assistant::Never(
                "it comes with the tool that looks things up, which is not built yet",
            ),
        },
        |app: App, _: Caller, params: WhereParams| async move { find(&app, &params).await },
    );
}

async fn find(app: &App, params: &WhereParams) -> AppResult<Answer> {
    let asked = params.queries.len() + params.refs.len();
    if asked == 0 {
        return Err(AppError::invalid("Send `queries` or `refs`"));
    }
    if asked > MOST {
        return Err(AppError::invalid(format!(
            "{asked} at once are more than {MOST}"
        )));
    }
    let lab = params
        .lab_id
        .as_deref()
        .map(str::trim)
        .filter(|lab| !lab.is_empty());
    let picture = picture::now(app)?;
    let view = picture.view();
    let mut all = Vec::with_capacity(asked);
    for of in &params.refs {
        all.push(by_ref(&view, of)?);
    }
    for query in &params.queries {
        if query.len() > 1_000 {
            return Err(AppError::invalid("A name has at most 1000 letters"));
        }
        all.push(by_text(&view, query, lab));
    }
    answer(app, &picture, all, PATIENCE).await
}

/// The answers for the first hits of a search, and for an address nothing is
/// written about.
pub(crate) async fn in_lines(
    app: &App,
    picture: &Picture,
    refs: &[Ref],
    bare: Option<&str>,
) -> AppResult<Vec<Where>> {
    let mut all: Vec<Asked> = {
        let view = picture.view();
        refs.iter()
            .map(|of| Asked::One(of_thing(&view, None, of.clone())))
            .collect()
    };
    all.extend(bare.map(|bare| by_text(&picture.view(), bare, None)));
    Ok(answer(app, picture, all, PATIENCE).await?.rows)
}

/// The place somebody wrote for it, as an answer has it.
pub(crate) fn written_at(view: &View<'_>, of: &Ref) -> Option<PlaceAt> {
    let place = crate::tree::written_place(view, of)?;
    Some(PlaceAt {
        id: place.id,
        of: place.of,
        path: place.path,
        sure: true,
        served_by: None,
        basis: place.basis,
        from: answer::From::Written,
    })
}

/// What somebody asked for, as far as the record and the inventory know it.
#[derive(Debug)]
pub(crate) enum Asked {
    One(Target),
    Several(Target, Vec<Known>),
    Nobody(Target, Vec<Known>),
}

/// The thing a reference names.
pub(crate) fn by_ref(view: &View<'_>, of: &str) -> AppResult<Asked> {
    let found = Ref::parse(of)
        .filter(|of| matches!(of.kind(), RefKind::Gear | RefKind::Place | RefKind::Port))
        .ok_or_else(|| {
            AppError::invalid(format!(
                "“{}” names no thing and no place",
                ports::one_line(of)
            ))
        })?;
    Ok(match view.canonical(&found) {
        Some(found) => Asked::One(of_thing(view, None, found)),
        None => Asked::Nobody(
            Target {
                query: Some(of.to_owned()),
                ..Target::default()
            },
            Vec::new(),
        ),
    })
}

fn of_thing(view: &View<'_>, query: Option<String>, of: Ref) -> Target {
    Target {
        query,
        lab: view.lab(&of),
        ip: view
            .device(&of)
            .map(|device| device.address.trim().to_owned())
            .filter(|address| address.parse::<IpAddr>().is_ok()),
        mac: view.gear(&of).and_then(|gear| gear.macs.first().cloned()),
        thing: Some(of),
        called: Vec::new(),
    }
}

fn by_text(view: &View<'_>, text: &str, lab: Option<&str>) -> Asked {
    let text = text.trim();
    let query = Some(text.to_owned());
    let mac = ident::mac(text);
    let ip = text.parse::<IpAddr>().ok().map(|ip| ip.to_string());
    let bare = Target {
        query: query.clone(),
        mac: mac.clone(),
        ip: ip.clone(),
        lab: lab.map(str::to_owned),
        ..Target::default()
    };
    let kinds: &[RefKind] = if mac.is_some() || ip.is_some() {
        &[RefKind::Gear]
    } else {
        &[RefKind::Gear, RefKind::Place]
    };
    let found = ident::find(view, text, Wanted::of(kinds).in_lab(lab));
    let found = match found {
        // Asked about one lab, what is real or in another is no answer.
        Ok(found) if lab.is_some() && view.lab(&found.of).as_deref() != lab => Err(Miss::Nothing {
            what: text.to_owned(),
            near: Vec::new(),
        }),
        found => found,
    };
    match found {
        Ok(found) => {
            let mut target = of_thing(view, query, found.of);
            // What was typed is looked for, whichever of its cards that is.
            target.mac = mac.or(target.mac);
            target.ip = ip.or(target.ip);
            Asked::One(target)
        }
        Err(Miss::Several { among, .. }) => Asked::Several(bare, among),
        Err(_) if mac.is_some() || ip.is_some() => Asked::One(bare),
        Err(miss) => {
            if let Some(port) = one_port(view, text, lab) {
                return Asked::One(of_thing(view, query, port));
            }
            let near = match miss {
                Miss::Nothing { near, .. } => near,
                _ => Vec::new(),
            };
            Asked::Nobody(bare, near)
        }
    }
}

/// "SW-B2 7": a port is where its switch is.
fn one_port(view: &View<'_>, text: &str, lab: Option<&str>) -> Option<Ref> {
    let wanted = Wanted::of(&[RefKind::Gear]).in_lab(lab);
    let all = ident::find_ports(view, text, wanted).ok()?;
    let mut ports = all.iter().flat_map(ident::PortsOf::refs);
    let port = ports.next()?;
    (ports.next().is_none() && view.lab(&port).as_deref() == lab).then_some(port)
}

/// Whether it is looked for at all, and by what.
enum Way {
    /// It is one of those that are not looked for, but looked at.
    Itself,
    Placed,
    Look(Vec<String>),
}

fn way(view: &View<'_>, kind: GearKind, target: &Target) -> Way {
    let Some(of) = &target.thing else {
        let what = target.mac.clone().or_else(|| target.ip.clone());
        return Way::Look(what.into_iter().collect());
    };
    if !of.is(RefKind::Gear) {
        return Way::Placed;
    }
    let device = view.device(of);
    if leads_on(kind) && device.is_some() && !wires::is_box(view, of) {
        return Way::Itself;
    }
    let mut what: Vec<String> = Vec::new();
    let typed = target.query.as_deref().and_then(ident::mac);
    what.extend(typed);
    what.extend(view.gear(of).into_iter().flat_map(|gear| gear.macs.clone()));
    // What answers at the address is looked for before its many cards.
    what.extend(target.ip.clone());
    let cards = device
        .iter()
        .flat_map(|device| device.names())
        .filter(|name| name.by == By::Mac)
        .filter_map(|name| ident::mac(&name.text));
    what.extend(cards);
    let mut met = std::collections::BTreeSet::new();
    what.retain(|one| met.insert(one.clone()));
    what.truncate(CARDS);
    if what.is_empty() {
        Way::Placed
    } else {
        Way::Look(what)
    }
}

/// Look for one: the first of its addresses that some switch has.
async fn look_for(app: &App, target: &mut Target, what: &[String]) -> Look {
    let mut best: Option<Look> = None;
    for one in what {
        let mut look = look::look(app, one, target.lab.as_deref()).await;
        // An address nobody out here has, and somebody in a lab: that is meant.
        if target.thing.is_none()
            && target.lab.is_none()
            && let Some(lab) = look.only_in().map(|lab| lab.lab_id.clone())
        {
            look = look::look(app, one, Some(&lab)).await;
            target.lab = Some(lab);
            return look;
        }
        if let (Look::Found(located), None) = (&look, &target.lab)
            && let Some(lab) = &located.network
        {
            // Only a lab knows it. Of a real thing that says nothing: a copy
            // of it in a lab has its addresses too.
            if target.thing.is_some() {
                look = Look::Found(Arc::new(Located {
                    network: None,
                    locations: Vec::new(),
                    ..Located::clone(located)
                }));
            } else {
                target.lab = Some(lab.lab_id.clone());
                return look;
            }
        }
        match (&look, &best) {
            (Look::Found(located), _) if !located.locations.is_empty() => return look,
            (Look::Found(_), Some(Look::Found(_))) => {}
            (Look::Found(_), _) | (_, None) => best = Some(look),
            _ => {}
        }
    }
    best.unwrap_or(Look::NoAddress)
}

/// What one side of the network, the real one or a lab, has said.
struct Side {
    devices: Vec<Arc<Seen>>,
    said: BTreeMap<String, Arc<Said>>,
    reading: Reading,
}

impl Side {
    fn of(app: &App, view: &View<'_>, lab: Option<&str>, now: i64) -> AppResult<Side> {
        let devices: Vec<Arc<Seen>> = view
            .readings
            .devices()
            .filter(|seen| seen.gone.is_none() && seen.lab.as_deref() == lab)
            .cloned()
            .collect();
        let said = tables::now(app, &devices)?;
        let reading = reading(view, &devices, &said, now);
        Ok(Side {
            devices,
            said,
            reading,
        })
    }
}

/// How many switches there are, and which of them were not read today.
fn reading(
    view: &View<'_>,
    devices: &[Arc<Seen>],
    said: &BTreeMap<String, Arc<Said>>,
    now: i64,
) -> Reading {
    let mut reading = Reading::default();
    for device in devices {
        let at = said
            .get(&device.id)
            .and_then(|said| said.learnt.as_ref().map(|learnt| learnt.at));
        let kind = ports::kind(view, &view.thing_of(&device.id));
        // A router with a table of addresses switches too; one without is no
        // switch that was forgotten.
        if at.is_none() && (kind != GearKind::Switch || !device.readable) {
            continue;
        }
        reading.of += 1;
        match at {
            Some(at) if now - at <= DAY => {
                reading.read += 1;
                reading.oldest_at = Some(reading.oldest_at.map_or(at, |oldest| oldest.min(at)));
            }
            at => reading.not_read.push(NotRead {
                device_id: device.id.clone(),
                name: device.name.clone(),
                why: at.map_or_else(
                    || "never".into(),
                    |at| format!("not since {}", crate::door::day(at)),
                ),
                since: at,
            }),
        }
    }
    reading
        .not_read
        .sort_by_cached_key(|one| ident::in_order(&one.name));
    reading
}

/// Answer all of them, as far as the time goes.
pub(crate) async fn answer(
    app: &App,
    picture: &Picture,
    all: Vec<Asked>,
    patience: Duration,
) -> AppResult<Answer> {
    let started = Instant::now();
    let uses = settings::get(app)?.uses;
    let mut looked: Vec<(Asked, Option<Look>)> = Vec::with_capacity(all.len());
    for asked in all {
        let asked = match asked {
            // That nothing is called so can only be said when all were asked.
            Asked::Nobody(target, _) if started.elapsed() > patience => Asked::One(target),
            Asked::Nobody(target, near) => named::by_others(app, target, near).await,
            asked => asked,
        };
        looked.push(match asked {
            Asked::One(mut target) => {
                let view = picture.view();
                let kind = target
                    .thing
                    .as_ref()
                    .map_or(GearKind::Unknown, |of| ports::kind(&view, of));
                match way(&view, kind, &target) {
                    Way::Look(_) if started.elapsed() > patience => (Asked::One(target), None),
                    Way::Look(what) => {
                        let look = look_for(app, &mut target, &what).await;
                        // An IP address says whose it is once the card behind
                        // it is known; and a switch is not looked for.
                        if target.thing.is_none()
                            && let Look::Found(located) = &look
                            && let Some(mac) = &located.mac
                        {
                            target.thing = ports::owner(&view, mac, target.lab.as_deref());
                            target.mac = target.mac.take().or_else(|| Some(mac.clone()));
                        }
                        let itself = target.thing.as_ref().is_some_and(|of| {
                            matches!(way(&view, ports::kind(&view, of), &target), Way::Itself)
                        });
                        (Asked::One(target), (!itself).then_some(look))
                    }
                    Way::Itself | Way::Placed => (Asked::One(target), None),
                }
            }
            asked => (asked, None),
        });
    }
    let now = util::now_ms();
    let view = picture.view();
    let mut sides: BTreeMap<Option<String>, Side> = BTreeMap::new();
    for (asked, _) in &looked {
        let (Asked::One(target) | Asked::Several(target, _) | Asked::Nobody(target, _)) = asked;
        if !sides.contains_key(&target.lab) {
            let side = Side::of(app, &view, target.lab.as_deref(), now)?;
            sides.insert(target.lab.clone(), side);
        }
    }
    let mut rows = said_of_all(app, &view, &looked, &sides, &uses, now);
    named::name_them(app, &view, &looked, &mut rows).await;
    // Of several sides the one that was asked about, which the first is.
    let first = looked.first().and_then(|(asked, _)| {
        let (Asked::One(target) | Asked::Several(target, _) | Asked::Nobody(target, _)) = asked;
        sides.remove(&target.lab)
    });
    Ok(Answer {
        at: now,
        reading: first.map(|side| side.reading).unwrap_or_default(),
        rows,
    })
}

/// What is said of each, in the order they were asked.
fn said_of_all(
    app: &App,
    view: &View<'_>,
    looked: &[(Asked, Option<Look>)],
    sides: &BTreeMap<Option<String>, Side>,
    uses: &[settings::Use],
    now: i64,
) -> Vec<Where> {
    let behind = ports::Behind::default();
    let mut rows = Vec::with_capacity(looked.len());
    for (asked, look) in looked {
        let (Asked::One(target) | Asked::Several(target, _) | Asked::Nobody(target, _)) = asked;
        let side = &sides[&target.lab];
        let basis = Basis {
            view,
            said: &side.said,
            now,
            behind: &behind,
        };
        let before = |mac: &str, _: Option<&str>| -> Vec<(String, String, i64)> {
            side.devices
                .iter()
                .filter_map(|device| {
                    let (at, port) = side.said.get(&device.id)?.before(app, device, mac)?;
                    Some((device.id.clone(), port, at))
                })
                .collect()
        };
        let judge = Judge {
            basis: &basis,
            uses,
            reading: &side.reading,
            before: &before,
        };
        rows.push(match (asked, look) {
            (Asked::Several(_, among), _) => judge.which(target, among),
            (Asked::Nobody(_, near), _) => judge.no_such(target, near),
            (Asked::One(_), Some(look)) => judge.looked(target, look),
            (Asked::One(_), None) => {
                let kind = target
                    .thing
                    .as_ref()
                    .map_or(GearKind::Unknown, |of| ports::kind(view, of));
                match (way(view, kind, target), &target.thing) {
                    (Way::Itself, Some(of)) => judge.itself(target, of),
                    (Way::Placed, Some(of)) => judge.placed(target, of),
                    _ => judge.not_looked(target),
                }
            }
        });
    }
    rows
}
