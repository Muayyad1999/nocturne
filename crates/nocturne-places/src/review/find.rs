//! Every difference there is now, worked out from the picture.
//!
//! Nothing of it is stored: what somebody puts right is gone with the next
//! question, whoever did it and wherever.

use std::collections::{BTreeMap, HashSet};

use nocturne_cabling::ident::{Names, Ref, RefKind, door_name, fold, in_order, same_name};
use nocturne_cabling::model::{Alias, Basis, GearState, PlaceKind};
use nocturne_cabling::op::{
    Cables, GearOp, Op, PlaceOp, PutGear, RetireGear, Said, SaveGear, SavePlace, Set,
};
use serde_json::json;

use super::words::{self, named};
use super::{Finding, Leans, Offer, Resting, Says, Word};
use crate::door::{hash_of_text, site_text};
use crate::picture::{Seen, View};
use crate::tree::basis_of;

/// So many things are named with a finding; of more, how many.
const NAMED: usize = 20;

/// One way to put it right.
#[derive(Clone, Debug)]
pub(super) struct Story {
    pub label: String,
    pub ops: Vec<Op>,
    /// Devices whose Site is to follow their place from now on.
    pub over: Vec<Ref>,
}

impl Story {
    fn of(label: impl Into<String>, ops: Vec<Op>) -> Story {
        Story {
            label: label.into(),
            ops,
            over: Vec::new(),
        }
    }
}

pub(super) struct Found {
    pub key: String,
    pub word: Word,
    pub text: String,
    /// What it is about, the first first.
    pub about: Vec<Ref>,
    pub written: Option<Says>,
    pub seen: Option<Says>,
    pub leans: Option<Leans>,
    pub since: i64,
    pub stories: Vec<Story>,
}

impl Found {
    pub fn shown(&self, view: &View<'_>, rests: Option<Resting>) -> Finding {
        Finding {
            key: self.key.clone(),
            word: self.word,
            text: self.text.clone(),
            port: None,
            refs: self
                .about
                .iter()
                .take(NAMED)
                .map(|of| named(view, of))
                .collect(),
            more: self.about.len().checked_sub(NAMED).filter(|more| *more > 0),
            written: self.written.clone(),
            seen: self.seen.clone(),
            leans: self.leans,
            since: self.since,
            story: None,
            offers: self
                .stories
                .iter()
                .map(|story| Offer {
                    label: story.label.clone(),
                    ops: story.ops.clone(),
                })
                .collect(),
            rests,
        }
    }

    /// The places it happens in, for whoever shows one of them.
    pub fn places(&self, view: &View<'_>) -> Vec<Ref> {
        self.about
            .iter()
            .filter_map(|of| match of.kind() {
                RefKind::Place => Some(of.clone()),
                _ => view.inside(of),
            })
            .collect()
    }
}

/// The key of a finding: what it is about, and what both sides say. Whoever
/// kept it is asked again when one of them says something else.
fn key(word: Word, about: &str, evidence: &[&str]) -> String {
    format!(
        "{}:{}",
        word.word(),
        hash_of_text(&format!("{about}\n{}", evidence.join("\n")))
    )
}

/// What a place is meant by the text of a Site.
enum Means {
    Nothing,
    These(Vec<Ref>),
}

pub(super) fn all(view: &View<'_>) -> Vec<Found> {
    let mut found = Vec::new();
    by_site(view, &mut found);
    gone(view, &mut found);
    of_one_name(view, &mut found);
    found.sort_by_cached_key(|found| (found.word, in_order(&found.text), found.key.clone()));
    found
}

/// The real devices there are, with a Site.
fn with_a_site<'a>(view: &View<'a>) -> impl Iterator<Item = (Ref, &'a Seen, &'a str)> {
    let view = *view;
    view.readings.devices().filter_map(move |device| {
        let site = device.site.trim();
        (device.lab.is_none() && device.gone.is_none() && !site.is_empty())
            .then(|| (view.thing_of(&device.id), &**device, site))
    })
}

/// The real places a text may mean: by any of their names, and written the way
/// a Site is where one name is not enough ("HQ / Main").
fn meant(view: &View<'_>, text: &str) -> Means {
    let last = text.rsplit(" / ").next().unwrap_or(text);
    let mut these: Vec<Ref> = Vec::new();
    for (wanted, whole) in [(text, true), (last, false)] {
        for key in fold(wanted).keys() {
            for of in view.records.called(key) {
                let fits = of.is(RefKind::Place)
                    && view.lab(of).is_none()
                    && !view.is_closed(of)
                    && (whole || site_text(view, of).is_some_and(|site| same_name(&site, text)));
                if fits && !these.contains(of) {
                    these.push(of.clone());
                }
            }
        }
    }
    if these.is_empty() {
        Means::Nothing
    } else {
        Means::These(these)
    }
}

fn by_site(view: &View<'_>, found: &mut Vec<Found>) {
    let mut unknown: BTreeMap<String, Vec<(Ref, &Seen)>> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for (of, device, site) in with_a_site(view) {
        // Somebody hides the reader, and everything would look contradicted.
        if view.records.is_unreadable(&of) {
            continue;
        }
        let at = view.inside(&of);
        let stands = at.as_ref().and_then(|at| site_text(view, at));
        if stands
            .as_deref()
            .is_some_and(|stands| same_name(stands, site))
        {
            continue;
        }
        match meant(view, site) {
            Means::Nothing => {
                let folded = door_name(site);
                names
                    .entry(folded.clone())
                    .or_insert_with(|| site.to_owned());
                unknown.entry(folded).or_default().push((of, device));
            }
            Means::These(these) => {
                let Some(at) = at else { continue };
                if let Some(one) = differs(view, &of, device, &at, stands, &these) {
                    found.push(one);
                }
            }
        }
    }
    for (folded, devices) in unknown {
        let site = names.remove(&folded).unwrap_or(folded);
        found.push(nobody_has(view, &site, devices));
    }
}

/// The place somebody wrote, and a Site that names another one.
fn differs(
    view: &View<'_>,
    of: &Ref,
    device: &Seen,
    at: &Ref,
    stands: Option<String>,
    these: &[Ref],
) -> Option<Found> {
    // Said more coarsely, or more exactly, it is the same place.
    let mut way = view.above(at);
    way.push(at.clone());
    let agree = these
        .iter()
        .any(|this| way.contains(this) || view.above(this).contains(at));
    if agree {
        return None;
    }
    let site = device.site.trim();
    let name = view.name(of);
    let path = view.spelled_path(at);
    let mut stories = Vec::new();
    if let [this] = these {
        stories.push(Story::of(
            format!("Put it in {}", view.name(this)),
            vec![put(of, this)],
        ));
    }
    if let Some(stands) = &stands {
        stories.push(Story {
            label: format!("Write “{stands}” into the inventory"),
            ops: vec![put(of, at)],
            over: vec![of.clone()],
        });
    }
    let written = basis_of(view, of);
    let looked = matches!(
        &written,
        Basis::Written {
            checked: Some(_),
            ..
        }
    );
    Some(Found {
        key: key(Word::SiteDiffers, of.as_str(), &[at.as_str(), site]),
        word: Word::SiteDiffers,
        text: format!(
            "{name} is written down in {path}, and the inventory has “{}” as its Site.",
            words::shown(site)
        ),
        about: vec![of.clone()],
        since: words::written_at(&written)
            .unwrap_or(device.made)
            .max(device.made),
        written: Some(Says {
            text: path,
            basis: Some(written),
        }),
        seen: Some(Says {
            text: words::shown(site),
            basis: None,
        }),
        // Nobody knows when the Site was typed; who went there and looked
        // knows better.
        leans: Some(if looked {
            Leans::Written
        } else {
            Leans::CannotTell
        }),
        stories,
    })
}

/// To that place. Where exactly it is in the one it leaves means nothing in
/// another, and where it stays it is kept.
fn put(of: &Ref, place: &Ref) -> Op {
    Op::Gear(GearOp::Put(PutGear {
        of: of.as_str().into(),
        rev: None,
        place: Some(place.as_str().into()),
        at: None,
        nowhere: None,
    }))
}

/// A Site no place is called by.
fn nobody_has(view: &View<'_>, site: &str, mut devices: Vec<(Ref, &Seen)>) -> Found {
    devices.sort_by_cached_key(|(of, device)| (in_order(&device.name), of.clone()));
    let about: Vec<Ref> = devices.iter().map(|(of, _)| of.clone()).collect();
    let homeless: Vec<&Ref> = about
        .iter()
        .filter(|of| view.inside(of).is_none())
        .collect();
    let shown = words::shown(site);
    let mut stories = Vec::new();
    if homeless.len() < about.len() {
        // Those that have a place are all in one building: it is another name
        // of that.
        let homes: HashSet<Ref> = about
            .iter()
            .filter_map(|of| stands_in(view, &view.inside(of)?))
            .collect();
        if let (1, Some(home)) = (homes.len(), homes.into_iter().next())
            && let Some(place) = view.place(&home)
        {
            let mut aliases = place.rec.aliases.clone();
            aliases.push(Alias {
                name: site.to_owned(),
                until: None,
            });
            let save = Op::Place(PlaceOp::Save(SavePlace {
                of: Some(home.as_str().into()),
                set: Set::new().with("aliases", json!(aliases)),
                ..SavePlace::default()
            }));
            stories.push(Story::of(
                format!("It is another name of {}", view.name(&home)),
                vec![save],
            ));
        }
    }
    // One name for the whole list of a step: two sites never share their text.
    let tmp = hash_of_text(&door_name(site));
    let mut ops: Vec<Op> = vec![Op::Place(PlaceOp::Save(SavePlace {
        tmp: Some(tmp.clone()),
        set: Set::new().with("name", site).with("kind", "building"),
        ..SavePlace::default()
    }))];
    ops.extend(homeless.iter().map(|of| {
        Op::Gear(GearOp::Put(PutGear {
            of: of.as_str().into(),
            rev: None,
            place: Some(Said(format!("tmp:{tmp}"))),
            at: None,
            nowhere: None,
        }))
    }));
    let label = match homeless.len() {
        0 => "Make a building of it".to_owned(),
        count => format!(
            "Make a building of it, with {} in it",
            crate::ops::counted(count, "device")
        ),
    };
    stories.push(Story::of(label, ops));
    let made = devices.iter().map(|(_, device)| device.made).min();
    let count = crate::ops::counted(about.len(), "device");
    let (have, no_place) = if about.len() == 1 {
        ("has", "it has no place")
    } else {
        ("have", "they have no place")
    };
    let rest = match homeless.len() {
        0 => String::new(),
        all if all == about.len() => format!(", so {no_place}"),
        some => format!("; {some} of them have no place"),
    };
    Found {
        key: key(Word::SiteWithoutBuilding, &door_name(site), &[]),
        word: Word::SiteWithoutBuilding,
        text: format!("{count} {have} “{shown}” as the Site, and no place is called so{rest}."),
        about,
        written: None,
        seen: Some(Says {
            text: shown,
            basis: None,
        }),
        leans: None,
        since: made.unwrap_or_default(),
        stories,
    }
}

/// The site or the building a place is in.
fn stands_in(view: &View<'_>, at: &Ref) -> Option<Ref> {
    std::iter::once(at.clone())
        .chain(view.above(at))
        .find(|of| {
            view.place(of)
                .is_some_and(|place| place.kind == PlaceKind::Site || place.kind.stands_alone())
        })
}

/// Somebody wrote something about a device that is no longer there.
fn gone(view: &View<'_>, found: &mut Vec<Found>) {
    for row in view.records.rows() {
        let Some(gear) = row.gear() else { continue };
        let of = &row.of;
        if gear.state == GearState::Retired || view.lab(of).is_some() {
            continue;
        }
        let Some(device) = view.device(of) else {
            continue;
        };
        let Some(since) = device.gone else { continue };
        let name = view.name(of);
        let cables = view.records.cables(of).len();
        let ends = match cables {
            0 => String::new(),
            1 => " One cable still ends on it.".into(),
            count => format!(" {count} cables still end on it."),
        };
        let at = match view.inside(of) {
            Some(at) => format!(" It is written down in {}.", view.spelled_path(&at)),
            None => String::new(),
        };
        let retire = |cables| {
            vec![Op::Gear(GearOp::Retire(RetireGear {
                of: of.as_str().into(),
                rev: None,
                cables,
            }))]
        };
        let stories = if cables == 0 {
            vec![Story::of("Put it aside", retire(None))]
        } else {
            vec![
                Story::of(
                    "Put it aside and take its cables out",
                    retire(Some(Cables::TakeOut)),
                ),
                Story::of(
                    "Put it aside and leave its cables",
                    retire(Some(Cables::Leave)),
                ),
            ]
        };
        found.push(Found {
            key: key(Word::DeviceGone, of.as_str(), &[]),
            word: Word::DeviceGone,
            text: format!(
                "{name} is no longer in the inventory, since {}.{at}{ends}",
                crate::door::day(since)
            ),
            about: vec![of.clone()],
            written: Some(Says {
                text: view
                    .inside(of)
                    .map_or_else(|| "without a place".into(), |at| view.spelled_path(&at)),
                basis: Some(basis_of(view, of)),
            }),
            seen: Some(Says {
                text: "not in the inventory".into(),
                basis: None,
            }),
            leans: Some(Leans::Seen),
            since,
            stories,
        });
    }
}

/// Two things somebody can only tell apart by where they are.
fn of_one_name(view: &View<'_>, found: &mut Vec<Found>) {
    let mut called: BTreeMap<String, Vec<Ref>> = BTreeMap::new();
    for of in view.things() {
        let away = view
            .gear(&of)
            .is_some_and(|gear| gear.state == GearState::Retired)
            || view.device(&of).is_some_and(|device| device.gone.is_some())
            || view.lab(&of).is_some();
        let name = view.name(&of);
        if away || name.trim().is_empty() {
            continue;
        }
        // Every rack has a "Panel 1", and that is how it should be. Of what
        // has electronics a name is how somebody looks for it.
        let within = if view.kind(&of).does().electronics || view.device_id(&of).is_some() {
            String::new()
        } else {
            view.inside(&of)
                .map_or_else(|| "-".into(), |at| at.to_string())
        };
        called
            .entry(format!("{}\n{within}", door_name(&name)))
            .or_default()
            .push(of);
    }
    for (_, mut these) in called {
        if these.len() < 2 {
            continue;
        }
        these.sort();
        let name = view.name(&these[0]);
        let refs: Vec<&str> = these.iter().map(Ref::as_str).collect();
        let places: Vec<String> = these
            .iter()
            .map(|of| match view.inside(of) {
                Some(at) => format!("in {}", view.spelled_path(&at)),
                None if view.device_id(of).is_some() => "in the inventory, without a place".into(),
                None => "without a place".into(),
            })
            .collect();
        let count = words::number(these.len());
        let since = these
            .iter()
            .filter_map(|of| {
                let made = view.device(of).map(|device| device.made);
                made.max(words::written_at(&basis_of(view, of)))
            })
            .max();
        found.push(Found {
            key: key(Word::SameName, &door_name(&name), &refs),
            word: Word::SameName,
            text: format!(
                "{count} things are called {name}: one {}.",
                words::each(&places)
            ),
            since: since.unwrap_or_default(),
            stories: are_one(view, &these).into_iter().collect(),
            about: these,
            written: None,
            seen: None,
            leans: None,
        });
    }
}

/// A box somebody wrote down by hand and a device nobody wrote anything about
/// are probably one: then the device is what the box is.
fn are_one(view: &View<'_>, these: &[Ref]) -> Option<Story> {
    let [one, other] = these else { return None };
    let (by_hand, device) = match (view.device_id(one), view.device_id(other)) {
        (None, Some(device)) if !view.records.knows(other) => (one, device),
        (Some(device), None) if !view.records.knows(one) => (other, device),
        _ => return None,
    };
    let save = Op::Gear(GearOp::Save(SaveGear {
        of: Some(by_hand.as_str().into()),
        set: Set::new().with("device_id", device),
        ..SaveGear::default()
    }));
    Some(Story::of("They are one thing", vec![save]))
}
