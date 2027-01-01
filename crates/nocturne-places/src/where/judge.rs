//! From what is known about one thing to the one line that says where it is.

use nocturne_cabling::ident;
use nocturne_cabling::ident::{Names, Ref, RefKind, Wanted};
use nocturne_cabling::model::{Basis as How, GearKind, PlaceKind};
use nocturne_cabling::op::{Op, PortOp, Set, Side as Ports, WritePorts};
use nocturne_cabling::rules::{
    self, Expected, Explained, Learnt, Medium, OnPort, inherits, leads_on,
};

use super::answer::{
    Do, From, ItsName, Last, NameFrom, Near, Offer, On as OnWritten, OnBox, OneOf, PlaceAt,
    Reading, ServedBy, Thing, WhenSeen, Where, Word,
};
use super::look::{Located, Look};
use super::ports::{Basis, Held, Maybe, On, one_line};
use super::wires;
use crate::door::day;
use crate::ops::counted;
use crate::picture;
use crate::settings::{Addresses, Use};
use crate::tree::{self, hangs};

/// What was asked for, and what is known of it before anybody looks.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub query: Option<String>,
    pub thing: Option<Ref>,
    pub mac: Option<String>,
    pub ip: Option<String>,
    pub lab: Option<String>,
    /// Addresses IPAM has under this one name.
    pub called: Vec<String>,
}

/// A table older than this says where something was.
const TOO_OLD: i64 = 24 * 60 * 60_000;
/// From here on the sentence says when the switch was read.
const SAID_WITH_ITS_TIME: i64 = 5 * 60_000;

pub struct Judge<'a> {
    pub basis: &'a Basis<'a>,
    pub uses: &'a [Use],
    pub reading: &'a Reading,
    /// What the tables before the last ones had, asked only when an address is
    /// in none of these.
    pub before: &'a dyn Fn(&str, Option<&str>) -> Vec<(String, String, i64)>,
}

/// An answer on its way.
struct Draft {
    row: Where,
    /// Sentences, in the order they are said.
    says: Vec<String>,
}

impl Judge<'_> {
    fn now(&self) -> i64 {
        self.basis.now
    }

    /// "14:02", or with its day when that is not today.
    pub fn when(&self, at: i64) -> String {
        use chrono::TimeZone;
        let Some(time) = chrono::Local.timestamp_millis_opt(at).single() else {
            return "some day".into();
        };
        let clock = time.format("%H:%M");
        if day(at) == day(self.now()) {
            return clock.to_string();
        }
        if self.now() - at < 300 * 24 * 60 * 60_000 {
            format!("{} {clock}", time.format("%-d %b"))
        } else {
            day(at)
        }
    }

    fn on_port(&self, port: &Ref) -> String {
        let name = port
            .gear_of_port()
            .map_or_else(String::new, |gear| self.basis.view.name(&gear));
        format!("{name} {}", self.basis.port_in_words(port))
    }

    /// The same, and when the switch was read if that is a while ago.
    fn on(&self, held: &Held) -> String {
        let port = self.on_port(&held.port);
        if self.now() - held.at > SAID_WITH_ITS_TIME {
            format!("{port} (read {})", self.when(held.at))
        } else {
            port
        }
    }

    fn draft(&self, target: &Target) -> Draft {
        let view = self.basis.view;
        let thing = target.thing.as_ref();
        let gear = thing.filter(|of| of.is(RefKind::Gear));
        let kind = gear.map(|of| self.basis.kind(of));
        let on = gear
            .and_then(|of| hangs::hangs_on(view, of))
            .map(|hangs| OnWritten {
                of: hangs.of,
                name: hangs.name,
                port: hangs.port,
                basis: hangs.basis,
                doubt: None,
            });
        let state = match gear {
            Some(of) => view.state(of, self.now()),
            None => picture::State {
                word: picture::Word::NotAsked,
                since: None,
                why: Some("it is not in the inventory".into()),
            },
        };
        Draft {
            row: Where {
                query: target.query.clone(),
                word: Word::Never,
                text: String::new(),
                how: Vec::new(),
                thing: Some(Thing {
                    of: target.thing.clone(),
                    device_id: gear.and_then(|of| view.device_id(of)).map(str::to_owned),
                    kind: kind.filter(|kind| *kind != GearKind::Unknown),
                    mac: target.mac.clone(),
                    ip: target.ip.clone(),
                    ..Thing::default()
                }),
                near: None,
                one_of: Vec::new(),
                on,
                place: thing.and_then(|of| super::written_at(view, of)),
                state,
                seen: None,
                last: None,
                offers: Vec::new(),
                candidates: Vec::new(),
            },
            says: Vec::new(),
        }
    }

    // --------------------------------------------------------------- places

    fn at(&self, place: &Ref, sure: bool, basis: How, from: From) -> Option<PlaceAt> {
        let view = self.basis.view;
        let mut path = tree::path_to(view, place);
        path.push(tree::PathPart::of(view, place)?);
        Some(PlaceAt {
            id: place.id().to_owned(),
            of: place.clone(),
            path,
            sure,
            served_by: None,
            basis,
            from,
        })
    }

    /// The building of a switch, a box, a radio, for what hangs on it: never
    /// its closet, because that is not where the camera is. Where no building
    /// is above it, the site it is at.
    fn building(&self, of: &Ref, sure: bool, because: &str, from: From) -> Option<PlaceAt> {
        let view = self.basis.view;
        let Some(stands) = view.inside(of) else {
            return self.by_its_site(of);
        };
        let mut way = vec![stands.clone()];
        way.extend(view.above(&stands));
        let kind = |of: &Ref| view.place(of).map(|place| place.kind);
        let building = way
            .iter()
            .find(|of| kind(of).is_some_and(PlaceKind::stands_alone))
            .or_else(|| way.iter().find(|of| kind(of) == Some(PlaceKind::Site)))?;
        let follows = How::Follows {
            because: because.to_owned(),
        };
        let mut at = self.at(building, sure, follows, from)?;
        at.served_by = (stands != *building).then(|| ServedBy {
            name: view.name(&stands),
            of: stands,
        });
        Some(at)
    }

    /// Nobody put the switch anywhere, and the inventory has a Site for it
    /// that is the name of one building or site.
    fn by_its_site(&self, of: &Ref) -> Option<PlaceAt> {
        let view = self.basis.view;
        let device = view.device(of)?;
        let text = device.site.trim();
        if text.is_empty() {
            return None;
        }
        let wanted = Wanted::of(&[RefKind::Place]).in_lab(device.lab.as_deref());
        let found = ident::find(view, text, wanted).ok()?.of;
        let fits = view.place(&found).is_some_and(|place| {
            (place.kind == PlaceKind::Site || place.kind.stands_alone())
                && place.closed.is_none()
                && view.lab(&found) == device.lab
        });
        if !fits {
            return None;
        }
        let because = format!(
            "the inventory has “{}” as the Site of {}",
            one_line(text),
            device.name
        );
        self.at(&found, false, How::Assumed { because }, From::SiteText)
    }

    fn in_words(&self, place: &PlaceAt) -> String {
        self.basis.view.spelled_path(&place.of)
    }

    // ------------------------------------------------------------- sentences

    /// Where somebody wrote that it is, with who and when.
    fn say_written(&self, draft: &mut Draft, of: &Ref) {
        let view = self.basis.view;
        let Some(place) = &draft.row.place else {
            return;
        };
        if place.from != From::Written {
            return;
        }
        let exactly = view
            .gear(of)
            .and_then(|gear| gear.at.as_ref())
            .map(|at| format!(", {}", tree::at_in_words(view, at, Some(&place.of))))
            .unwrap_or_default();
        let said = match &place.basis {
            How::Written { at, by, .. } => format!(" ({by}, {})", day(*at)),
            _ => String::new(),
        };
        let text = format!("In {}{exactly}{said}", self.in_words(place));
        draft.says.push(text);
    }

    /// The building that follows from where it hangs. What somebody wrote is
    /// kept, and where the two disagree both are said.
    fn put_place(&self, draft: &mut Draft, follows: Option<PlaceAt>) {
        let Some(follows) = follows else {
            return;
        };
        let view = self.basis.view;
        let because = match &follows.basis {
            How::Follows { because } | How::Assumed { because } => because.clone(),
            _ => String::new(),
        };
        let words = self.in_words(&follows);
        match &draft.row.place {
            Some(written) => {
                let agree =
                    written.of == follows.of || view.above(&written.of).contains(&follows.of);
                if agree {
                    draft.row.how.push(format!("{words} agrees: {because}."));
                } else if view.above(&follows.of).contains(&written.of) {
                    // Somebody wrote the campus, and this is the building.
                    draft.says.push(if follows.sure {
                        format!("More exactly in {words}, because {because}")
                    } else {
                        format!("Probably in {words} there: {because}")
                    });
                    draft.row.place = Some(follows);
                } else {
                    draft.says.push(format!(
                        "It is written down in {}, and the network shows it in {words}",
                        self.in_words(written)
                    ));
                }
            }
            None => {
                let text = if follows.sure {
                    format!("In {words}, because {because}")
                } else {
                    format!("Probably in {words}: {because}")
                };
                draft.says.push(text);
                if let Some(served) = &follows.served_by {
                    draft
                        .row
                        .how
                        .push(format!("It is served from {}.", served.name));
                }
                draft.row.place = Some(follows);
            }
        }
    }

    fn offer(draft: &mut Draft, does: Do, label: String, to: &Ref) {
        draft.row.offers.push(Offer {
            does,
            label,
            ops: Vec::new(),
            to: Some(to.clone()),
        });
    }

    /// Nobody said where this stands, and somebody's building follows from it.
    fn ask_for_its_place(&self, draft: &mut Draft, of: &Ref) {
        let name = self.basis.view.name(of);
        if self.basis.view.inside(of).is_none() {
            draft
                .says
                .push(format!("Nobody has said in which building {name} is"));
        } else {
            draft.says.push(format!(
                "{name} has a place, and nobody has said in which building that is"
            ));
        }
        Self::offer(draft, Do::SetPlace, format!("Set the place of {name}"), of);
    }

    fn done(&self, mut draft: Draft, target: &Target) -> Where {
        if draft.row.word != Word::Which
            && draft.row.word != Word::NoSuch
            && draft.row.place.is_none()
            && let Some(of) = target.thing.as_ref().filter(|of| of.is(RefKind::Gear))
            && !draft
                .row
                .offers
                .iter()
                .any(|offer| offer.to.as_ref() == Some(of))
        {
            Self::offer(&mut draft, Do::SetPlace, "Set its place".into(), of);
        }
        draft.row.text = sentence(&draft.says);
        draft.row
    }

    // ------------------------------------------------------------ the answer

    pub fn which(&self, target: &Target, among: &[ident::Known]) -> Where {
        let mut draft = self.draft(&Target {
            query: target.query.clone(),
            ..Target::default()
        });
        let view = self.basis.view;
        draft.row.thing = None;
        draft.row.word = Word::Which;
        draft.row.candidates = crate::ops::candidates(view, among);
        draft.says.push(if target.called.is_empty() {
            format!(
                "{} things are called that",
                number(draft.row.candidates.len())
            )
        } else {
            format!(
                "{} addresses are called that, by IPAM: {}",
                number(target.called.len()),
                rules::listing(&target.called, 4)
            )
        });
        self.done(draft, target)
    }

    pub fn no_such(&self, target: &Target, near: &[ident::Known]) -> Where {
        let mut draft = self.draft(target);
        draft.row.thing = None;
        draft.row.word = Word::NoSuch;
        draft.row.candidates = crate::ops::candidates(self.basis.view, near);
        let query = target.query.clone().unwrap_or_default();
        let nearly = match draft.row.candidates.as_slice() {
            [] => String::new(),
            [one, ..] => format!(". {}?", one.name),
        };
        draft.says.push(format!(
            "Nothing is called “{}”, and it is no address{nearly}",
            one_line(&query)
        ));
        self.done(draft, target)
    }

    pub fn not_looked(&self, target: &Target) -> Where {
        let mut draft = self.draft(target);
        draft.row.word = Word::NotLooked;
        if let Some(of) = &target.thing {
            self.say_written(&mut draft, of);
        }
        draft
            .says
            .push("There was no time to look for it in this answer".into());
        self.done(draft, target)
    }

    /// It is a switch, a router or a radio that the inventory has.
    pub fn itself(&self, target: &Target, of: &Ref) -> Where {
        let view = self.basis.view;
        let mut draft = self.draft(target);
        draft.row.word = Word::Itself;
        let name = view.name(of);
        match &draft.row.place {
            Some(place) => {
                let exactly = view
                    .gear(of)
                    .and_then(|gear| gear.at.as_ref())
                    .map(|at| format!(", {}", tree::at_in_words(view, at, Some(&place.of))))
                    .unwrap_or_default();
                let words = self.in_words(place);
                draft.says.push(format!("{name}: {words}{exactly}"));
            }
            None => match self.by_its_site(of) {
                // No place, and a hint from where somebody did say something.
                Some(hint) => {
                    draft.says.push(format!(
                        "{name}: nobody has set its place. Its Site in the inventory is {}",
                        self.in_words(&hint)
                    ));
                }
                None => draft
                    .says
                    .push(format!("{name}: nobody has said where it stands")),
            },
        }
        self.say_what_it_hangs_on(&mut draft);
        self.done(draft, target)
    }

    fn say_what_it_hangs_on(&self, draft: &mut Draft) {
        if let Some(on) = &draft.row.on {
            let text = match &on.port {
                Some(port) => format!("It hangs on {} {}", on.name, said_port(port)),
                None => format!("It hangs on {}, port not known", on.name),
            };
            draft.says.push(text);
        }
    }

    /// Nothing to look for in any table.
    pub fn placed(&self, target: &Target, of: &Ref) -> Where {
        let mut draft = self.draft(target);
        draft.row.word = Word::Placed;
        if of.is(RefKind::Place) {
            draft.row.thing = None;
            draft.says.push(self.basis.view.spelled_path(of));
            return self.done(draft, target);
        }
        if of.is(RefKind::Port) {
            draft.says.push(self.on_port(of));
            self.say_written(&mut draft, of);
            return self.done(draft, target);
        }
        self.say_written(&mut draft, of);
        if draft.row.place.is_none() {
            draft.says.push("Nobody has said where it is".into());
        }
        self.say_what_it_hangs_on(&mut draft);
        draft.says.push("It has no address to look for".into());
        self.done(draft, target)
    }

    /// Looked for, and this is what came of it.
    pub fn looked(&self, target: &Target, look: &Look) -> Where {
        let mut draft = self.draft(target);
        let located = match look {
            Look::Found(located) => located,
            other => return self.not_found(draft, target, other),
        };
        if let Some(thing) = draft.row.thing.as_mut() {
            thing.mac = thing.mac.take().or_else(|| located.mac.clone());
            thing.ip = thing.ip.take().or_else(|| located.ip.clone());
            thing.maker.clone_from(&located.vendor);
        }
        if let (Some(ip), Some(mac)) = (&located.ip, &located.mac) {
            draft.row.how.push(format!(
                "{ip} has the address {mac}, by the router that was read."
            ));
        }
        let all = self
            .basis
            .all_held(&located.locations, target.thing.as_ref());
        let (now, old): (Vec<Held>, Vec<Held>) = all
            .into_iter()
            .partition(|held| self.now() - held.at <= TOO_OLD);
        if now.is_empty() {
            return self.no_longer(draft, target, located, &old);
        }
        draft.row.seen = now
            .iter()
            .map(|held| held.at)
            .max()
            .map(|last_at| WhenSeen { last_at });
        for held in &now {
            let leads = match (held.to.first(), held.strangers.first()) {
                (Some(to), _) => format!(", which leads to {}", self.basis.view.name(to)),
                (None, Some(name)) => format!(", which leads to “{name}”"),
                (None, None) if !held.maybe.is_empty() => {
                    format!(", which may lead to {}", names_of(&held.maybe))
                }
                (None, None) => String::new(),
            };
            let text = format!(
                "{} has it{leads}; read {}.",
                self.on_port(&held.port),
                self.when(held.at)
            );
            draft.row.how.push(text);
        }
        if let Some(of) = &target.thing {
            self.say_written(&mut draft, of);
        }
        match self.basis.nearest(now) {
            On::One(held) => self.on_one(&mut draft, target, &held),
            On::Several(all) => self.on_several(&mut draft, &all),
            On::Between(all) => self.between(&mut draft, &all),
            On::Beyond(held, to) => self.beyond(&mut draft, &held, &to),
            On::Stranger(held, name) => {
                draft.row.word = Word::Behind;
                draft.says.push(format!(
                    "Behind {}, where “{name}” names itself, which is not in the inventory",
                    self.on(&held)
                ));
                draft.row.near = Some(self.near(&held));
            }
            On::Bundle(held) => {
                draft.row.word = Word::Behind;
                draft.says.push(format!(
                    "Behind {}: several ports used as one, which {} does not name. They may lead \
                     to {}",
                    self.on(&held),
                    self.basis.view.name(&held.switch),
                    names_of(&held.maybe)
                ));
                draft.row.near = Some(self.near(&held));
                for (name, of) in held
                    .maybe
                    .iter()
                    .filter_map(|one| Some((&one.name, one.of.as_ref()?)))
                    .filter(|(_, of)| {
                        self.basis
                            .said_by(of)
                            .is_none_or(|said| said.learnt.is_none())
                    })
                    .take(3)
                {
                    Self::offer(&mut draft, Do::Read, format!("Read {name}"), of);
                }
            }
            On::None => draft.says.push("In no table".into()),
        }
        self.done(draft, target)
    }

    fn learnt(&self, held: &Held) -> Vec<Learnt> {
        let Some(said) = self.basis.said_by(&held.switch) else {
            return Vec::new();
        };
        let lab = held.device.lab.as_deref();
        said.on(&held.key)
            .map(|mac| {
                let thing = self.basis.owner(mac, lab);
                Learnt {
                    mac: mac.to_owned(),
                    kind: thing
                        .as_ref()
                        .map_or(GearKind::Unknown, |of| self.basis.kind(of)),
                    thing,
                }
            })
            .collect()
    }

    fn near(&self, held: &Held) -> Near {
        let on = self
            .basis
            .said_by(&held.switch)
            .map_or(0, |said| said.on(&held.key).count());
        self.basis.near(held, on.saturating_sub(1))
    }

    /// What somebody wrote it hangs on, and the network shows it elsewhere.
    fn doubt(&self, draft: &mut Draft, held: &Held) {
        let Some(on) = draft.row.on.as_mut() else {
            return;
        };
        let here = on.of == held.switch
            && on
                .port
                .as_deref()
                .is_none_or(|port| self.basis.view.port_shown(&held.port).as_deref() == Some(port))
            || held.wired.boxes.contains(&on.of)
            || held.wired.access_points.contains(&on.of);
        if !here {
            on.doubt = Some(format!(
                "the network shows it on {}",
                self.on_port(&held.port)
            ));
        }
    }

    fn on_one(&self, draft: &mut Draft, target: &Target, held: &Held) {
        let view = self.basis.view;
        let near = self.near(held);
        let others = near.others;
        draft.row.near = Some(near);
        self.doubt(draft, held);
        if !held.wired.radios.is_empty() {
            return self.over_the_air(draft, held);
        }
        if !held.wired.boxes.is_empty() {
            return self.on_a_box(draft, target, held);
        }
        let learnt = self.learnt(held);
        let heard = self.basis.heard(held);
        let used_for = self.used_for(held);
        let explained = rules::explained(&OnPort {
            learnt: &learnt,
            heard: &heard,
            used_for,
        });
        let own = target.thing.as_ref().map(|of| self.basis.kind(of));
        // A phone among them, an access point, a host: by its name.
        let called = |kind: GearKind| {
            held.wired
                .access_points
                .iter()
                .chain(learnt.iter().filter_map(|one| one.thing.as_ref()))
                .find(|of| self.basis.kind(of) == kind)
        };
        let on = self.on(held);
        let access_point = called(GearKind::AccessPoint).cloned();
        let says_so = heard.iter().any(|one| one.kind == GearKind::AccessPoint);
        let Some(mut explained) = explained else {
            draft.row.word = Word::Behind;
            draft.says.push(format!(
                "Behind {on} with {}; nobody has named what is there",
                counted(others, "other")
            ));
            Self::offer(draft, Do::NameBox, "Name what is there".into(), &held.port);
            return;
        };
        if explained == Explained::Alone && access_point.is_some() {
            explained = Explained::AccessPoint;
        }
        let of_wireless = explained == Explained::AccessPoint
            && own != Some(GearKind::AccessPoint)
            && (access_point.is_some() || says_so);
        if of_wireless {
            draft.row.word = Word::Wifi;
            let name = access_point
                .as_ref()
                .map_or_else(|| "the access point".into(), |of| view.name(of));
            draft.says.push(format!(
                "On the wireless of {name}, which is on {on}; it moves"
            ));
            let because = format!("{name} is there, and its wireless reaches further");
            let place = access_point
                .as_ref()
                .filter(|of| view.inside(of).is_some())
                .and_then(|of| self.building(of, false, &because, From::AccessPoint))
                .or_else(|| self.building(&held.switch, false, &because, From::AccessPoint));
            return self.put_place(draft, place);
        }
        draft.row.word = if explained == Explained::Alone {
            Word::Port
        } else {
            Word::Shared
        };
        let text = match &explained {
            Explained::Alone => format!("On {on}, alone there"),
            Explained::Phone if own == Some(GearKind::Phone) => {
                format!("On {on}, with the computer behind it")
            }
            Explained::Phone => {
                let phone = called(GearKind::Phone)
                    .map_or("a phone".into(), |of| format!("phone {}", view.name(of)));
                format!("On {on}, through {phone}")
            }
            Explained::AccessPoint if own == Some(GearKind::AccessPoint) => {
                format!(
                    "On {on} itself, with {}",
                    counted(others, "wireless client")
                )
            }
            Explained::AccessPoint => format!(
                "On {on}, with {} that look like wireless ones",
                counted(others, "other")
            ),
            Explained::OneMachine => {
                let host = called(GearKind::Hypervisor).or_else(|| {
                    learnt
                        .iter()
                        .find_map(|one| one.thing.as_ref().filter(|of| view.device(of).is_some()))
                });
                match host {
                    Some(host) => format!(
                        "On {on}, one of {} of {}",
                        counted(others + 1, "address"),
                        view.name(host)
                    ),
                    None => format!(
                        "On {on}, in one machine with {}",
                        counted(others, "virtual one")
                    ),
                }
            }
            Explained::Recorder => {
                let recorder =
                    called(GearKind::Recorder).map_or("a recorder".into(), |of| view.name(of));
                format!("On {on}, with what hangs on {recorder}")
            }
            Explained::Use(name) => format!(
                "On {on}, which is for {}, with {}",
                one_line(name),
                counted(others, "other")
            ),
        };
        draft.says.push(text);
        if explained == Explained::Alone {
            self.its_own_word(draft, held);
        }
        self.building_of_the_port(draft, target, held, own);
    }

    /// Alone on a port, whoever names itself there is this.
    fn its_own_word(&self, draft: &mut Draft, held: &Held) {
        let Some(said) = self.basis.said_by(&held.switch) else {
            return;
        };
        if let [one] = said.heard_on(&held.key)
            && !one.name.is_empty()
            && let Some(thing) = draft.row.thing.as_mut()
        {
            thing.name = Some(ItsName {
                text: one_line(&one.name),
                from: NameFrom::Device,
                at: Some(held.at),
            });
        }
    }

    fn used_for(&self, held: &Held) -> Option<(&str, Expected)> {
        let id = self
            .basis
            .view
            .records
            .row(&held.port)?
            .port()?
            .use_for
            .as_deref()?;
        let one = self.uses.iter().find(|one| one.id == id)?;
        let expected = match one.expects.addresses {
            Addresses::One => Expected::One,
            Addresses::Few => Expected::Few,
            Addresses::Many => Expected::Many,
        };
        Some((one.name.as_str(), expected))
    }

    fn building_of_the_port(
        &self,
        draft: &mut Draft,
        target: &Target,
        held: &Held,
        own: Option<GearKind>,
    ) {
        let view = self.basis.view;
        let port = self.on_port(&held.port);
        // Of an address nobody knows more about, that it is at the edge is
        // known from the port: nothing on it hands anything on.
        if let Some(own) = own.filter(|own| !inherits(*own)) {
            if draft.row.place.is_none()
                && let Some(of) = &target.thing
            {
                if own == GearKind::Unknown {
                    draft.says.push(
                        "Nobody has said what it is, so its building is not taken from the switch"
                            .into(),
                    );
                    Self::offer(draft, Do::SayKind, "Say what it is".into(), of);
                } else {
                    draft.says.push(format!(
                        "A {} may stand in another building than what it hangs on, so nothing is \
                         said about where it is",
                        own.label()
                    ));
                }
            }
            return;
        }
        let one_building = view
            .records
            .row(&held.port)
            .and_then(|row| row.port()?.one_building);
        let medium = self
            .basis
            .said_by(&held.switch)
            .map_or(Medium::NotKnown, |said| said.medium(&held.key));
        let (sure, because) = match (one_building, medium) {
            (Some(true), _) | (None, Medium::Copper) => (true, format!("it is on {port}")),
            (Some(false), _) => {
                draft
                    .says
                    .push(format!("The cable in {port} leaves the building"));
                return;
            }
            (None, Medium::Fibre) => (
                false,
                format!("it is on {port}, and fibre may lead to another one"),
            ),
            (None, Medium::Cage) => (
                false,
                format!("it is on {port}, and what the module there is made of is not known"),
            ),
            (None, Medium::NotKnown) => (
                false,
                format!("it is on {port}, which does not say whether that is copper or fibre"),
            ),
        };
        let place = self.building(&held.switch, sure, &because, From::Switch);
        if place.is_none() && draft.row.place.is_none() {
            return self.ask_for_its_place(draft, &held.switch);
        }
        // What somebody wrote needs no tap, unless it says less than this.
        let by_hand = match (&draft.row.place, &place) {
            (Some(written), Some(place)) => !view.above(&place.of).contains(&written.of),
            (written, _) => written.is_some(),
        };
        if let Some(place) = &place
            && !by_hand
        {
            if place.from == From::SiteText {
                let name = view.name(&held.switch);
                Self::offer(
                    draft,
                    Do::SetPlace,
                    format!("Set the place of {name}"),
                    &held.switch,
                );
            } else if !place.sure {
                draft.row.offers.push(Offer {
                    does: Do::SameBuilding,
                    label: format!("The cable stays in {}", view.name(&place.of)),
                    ops: vec![Op::Port(PortOp::Write(WritePorts {
                        ports: Ports::Said((&held.port).into()),
                        set: Set::new().with("one_building", true),
                        rev: None,
                    }))],
                    to: Some(held.port.clone()),
                });
            }
        }
        self.put_place(draft, place);
    }

    fn on_a_box(&self, draft: &mut Draft, target: &Target, held: &Held) {
        let view = self.basis.view;
        let on = self.on(held);
        let boxes = &held.wired.boxes;
        let written = target
            .thing
            .as_ref()
            .and_then(|of| wires::written_on(view, of, boxes));
        // Of a box that hangs on another one, the way up is through that.
        let (gear, port) = match (&written, boxes.as_slice()) {
            (Some((gear, port, cable)), _) => {
                let on = match boxes.first() {
                    Some(first) if first != gear => format!("{on}, through {}", view.name(first)),
                    _ => on,
                };
                if let Some(port) = port {
                    draft.row.word = Word::BoxPort;
                    let said = match tree::basis_of(view, cable) {
                        How::Written { at, by, .. } => format!(" ({by}, {})", day(at)),
                        _ => String::new(),
                    };
                    draft.says.push(format!(
                        "On {}{said}, which hangs on {on}",
                        self.on_port(port)
                    ));
                } else {
                    draft.row.word = Word::Box;
                    draft
                        .says
                        .push(format!("On {}, which hangs on {on}", view.name(gear)));
                }
                (gear.clone(), port.clone())
            }
            (None, [only]) => {
                draft.row.word = Word::Box;
                draft.says.push(format!(
                    "On {}, port not known: its ports cannot be read. It hangs on {on}",
                    view.name(only)
                ));
                (only.clone(), None)
            }
            (None, several) => return self.on_one_of(draft, held, several),
        };
        let name = view.name(&gear);
        let shown = port.as_ref().and_then(|port| view.port_shown(port));
        draft.row.on = draft.row.on.take().or_else(|| {
            Some(OnWritten {
                of: gear.clone(),
                name: name.clone(),
                port: shown,
                basis: How::Follows {
                    because: format!(
                        "{name} is the only thing written on {}",
                        self.on_port(&held.port)
                    ),
                },
                doubt: None,
            })
        });
        self.place_of_the_box(draft, target, &gear);
    }

    fn place_of_the_box(&self, draft: &mut Draft, target: &Target, gear: &Ref) {
        let name = self.basis.view.name(gear);
        let own = target.thing.as_ref().map(|of| self.basis.kind(of));
        if own.is_some_and(leads_on) {
            return;
        }
        let place = self.building(gear, true, &format!("it is on {name}"), From::Box);
        if draft.row.place.is_none() {
            match &place {
                None => self.ask_for_its_place(draft, gear),
                // Its Site is a hint; its place would be an answer.
                Some(place) if place.from == From::SiteText => {
                    Self::offer(
                        draft,
                        Do::SetPlace,
                        format!("Set the place of {name}"),
                        gear,
                    );
                }
                Some(_) => {}
            }
        }
        self.put_place(draft, place);
    }

    fn on_one_of(&self, draft: &mut Draft, held: &Held, several: &[Ref]) {
        let view = self.basis.view;
        draft.row.word = Word::OneOf;
        let names: Vec<String> = several.iter().map(|of| view.name(of)).collect();
        draft.says.push(format!(
            "On {}: {} on {}",
            either(&names),
            if names.len() == 2 {
                "both hang"
            } else {
                "all of them hang"
            },
            self.on(held)
        ));
        draft.row.one_of = several
            .iter()
            .map(|of| OneOf {
                near: None,
                on_box: Some(OnBox {
                    of: of.clone(),
                    name: view.name(of),
                    port: None,
                }),
                place: self.building(of, true, &format!("{} is there", view.name(of)), From::Box),
            })
            .collect();
        let mut places = draft.row.one_of.iter().map(|one| one.place.clone());
        let shared = places
            .next()
            .flatten()
            .filter(|first| places.all(|other| other.is_some_and(|other| other.of == first.of)));
        match shared {
            Some(mut place) => {
                place.served_by = None;
                place.basis = How::Follows {
                    because: "all of them are there".into(),
                };
                self.put_place(draft, Some(place));
            }
            None if draft.row.place.is_none() => {
                let unknown: Vec<Ref> = draft
                    .row
                    .one_of
                    .iter()
                    .filter(|one| one.place.is_none())
                    .filter_map(|one| Some(one.on_box.as_ref()?.of.clone()))
                    .collect();
                if let Some(first) = unknown.first() {
                    self.ask_for_its_place(draft, first);
                } else {
                    draft
                        .says
                        .push("They are not in one building, so that is not known".into());
                }
            }
            None => {}
        }
    }

    fn over_the_air(&self, draft: &mut Draft, held: &Held) {
        let view = self.basis.view;
        draft.row.word = Word::Air;
        let radio = &held.wired.radios[0];
        let name = view.name(radio);
        let on = self.on(held);
        let Some(far) = wires::far_radio(view, radio).filter(|_| held.wired.radios.len() == 1)
        else {
            draft.says.push(format!(
                "Behind the radio {name}, which hangs on {on}; nobody has written where it leads"
            ));
            return;
        };
        let other = view.name(&far);
        draft.says.push(format!(
            "Behind the radio link {name} – {other}, on the side of {other}. It hangs on {on}"
        ));
        let place = self.building(&far, true, &format!("{other} is there"), From::Radio);
        if place.is_none() && draft.row.place.is_none() {
            self.ask_for_its_place(draft, &far);
        }
        self.put_place(draft, place);
    }

    fn on_several(&self, draft: &mut Draft, all: &[Held]) {
        draft.row.word = Word::Behind;
        let ports: Vec<String> = all.iter().map(|held| self.on(held)).collect();
        draft.says.push(format!(
            "Behind {}: nobody can say which of them leads to the other",
            either(&ports)
        ));
        self.name_all(draft, all);
        if let Some(first) = all.first() {
            Self::offer(draft, Do::NameBox, "Name what is there".into(), &first.port);
        }
    }

    fn name_all(&self, draft: &mut Draft, all: &[Held]) {
        draft.row.one_of = all
            .iter()
            .map(|held| OneOf {
                near: Some(self.near(held)),
                ..OneOf::default()
            })
            .collect();
    }

    fn between(&self, draft: &mut Draft, all: &[Held]) {
        draft.row.word = Word::OneOf;
        let ports: Vec<String> = all.iter().map(|held| self.on(held)).collect();
        draft.says.push(format!(
            "Between {}, on something nobody can read",
            listed(&ports, "and")
        ));
        self.name_all(draft, all);
        if let Some(first) = all.first() {
            Self::offer(draft, Do::NameBox, "Name what is there".into(), &first.port);
        }
    }

    fn beyond(&self, draft: &mut Draft, held: &Held, to: &Ref) {
        let view = self.basis.view;
        draft.row.word = Word::BehindSwitch;
        draft.row.near = Some(self.near(held));
        let name = view.name(to);
        let on = self.on(held);
        let read = self
            .basis
            .said_by(to)
            .and_then(|said| said.learnt.as_ref().map(|learnt| learnt.at));
        let device = view.device(to).map(|device| device.id.clone());
        match read {
            Some(at) => {
                draft.says.push(format!(
                    "Behind {name}, read at {} without it. That is on {on}",
                    self.when(at)
                ));
            }
            None => {
                draft.says.push(format!(
                    "On {name} or behind it; {name} was never read. That is on {on}"
                ));
            }
        }
        if device.is_some() {
            Self::offer(draft, Do::Read, format!("Read {name}"), to);
        }
        if draft.row.place.is_none() {
            let because = format!("{name} is there, and the next one may stand elsewhere");
            let place = self.building(to, false, &because, From::Switch);
            self.put_place(draft, place);
        }
    }

    /// In no table of today. Perhaps in an older one.
    fn no_longer(
        &self,
        mut draft: Draft,
        target: &Target,
        located: &Located,
        old: &[Held],
    ) -> Where {
        let thing = target.thing.as_ref();
        if let Some(of) = thing {
            self.say_written(&mut draft, of);
        }
        let mut before: Vec<Held> = old.to_vec();
        if before.is_empty()
            && let Some(mac) = located.mac.as_deref()
        {
            before = (self.before)(mac, target.lab.as_deref())
                .into_iter()
                .filter_map(|(device, port, at)| self.basis.held(&device, &port, None, at, thing))
                .collect();
        }
        // The last of those that led nowhere else, else simply the last.
        before.sort_by_key(|held| (held.to.is_empty() && held.strangers.is_empty(), held.at));
        let Some(held) = before.pop() else {
            return self.never(draft, target);
        };
        draft.row.word = Word::Last;
        draft.row.seen = Some(WhenSeen { last_at: held.at });
        draft.says.push(format!(
            "Not seen now. Until {} on {}",
            self.when(held.at),
            self.on_port(&held.port)
        ));
        let leads_nowhere = held.to.is_empty() && held.strangers.is_empty();
        let edge = thing.is_none_or(|of| inherits(self.basis.kind(of)));
        let place = (leads_nowhere && edge && held.wired.boxes.is_empty())
            .then(|| {
                let because = format!("it was on {}", self.on_port(&held.port));
                self.building(&held.switch, false, &because, From::Switch)
            })
            .flatten();
        if let Some(place) = &place
            && draft.row.place.is_none()
        {
            draft.says.push(format!(
                "{} is in {}",
                view_name(self, &held.switch),
                self.in_words(place)
            ));
        }
        draft.row.last = Some(Last {
            near: self.near(&held),
            place,
            until: held.at,
        });
        self.done(draft, target)
    }

    fn not_found(&self, mut draft: Draft, target: &Target, look: &Look) -> Where {
        if let Some(of) = &target.thing {
            self.say_written(&mut draft, of);
        }
        match look {
            Look::NoMac(_) => {
                draft.row.word = Word::NoMac;
                draft.says.push(format!(
                    "No router that was read lists {}, so there is no address to look for",
                    target.ip.as_deref().unwrap_or("it")
                ));
                self.done(draft, target)
            }
            // Nobody looked, which is not the same as in no table.
            Look::NoMap => {
                draft.row.word = Word::NotLooked;
                draft
                    .says
                    .push("This build cannot look for addresses: it has no map".into());
                self.done(draft, target)
            }
            Look::Failed(why) => {
                draft.row.word = Word::NotLooked;
                draft.says.push(format!(
                    "The map could not say: {}",
                    why.trim_end_matches('.')
                ));
                self.done(draft, target)
            }
            Look::NoAddress | Look::Found(_) => {
                draft.row.word = Word::Placed;
                draft
                    .says
                    .push("It has said no address of its own that could be looked for".into());
                self.done(draft, target)
            }
        }
    }

    fn never(&self, mut draft: Draft, target: &Target) -> Where {
        let reading = self.reading;
        if reading.read == 0 {
            draft.row.word = Word::NotRead;
            draft.says.push("No switch has been read yet".into());
        } else {
            draft.row.word = Word::Never;
            let mut text = format!(
                "In no table. {} of {} {} read",
                reading.read,
                counted(reading.of, "switch"),
                if reading.of == 1 { "was" } else { "were" }
            );
            let missing: Vec<String> = reading
                .not_read
                .iter()
                .map(|one| format!("{} ({})", one.name, one.why))
                .collect();
            if !missing.is_empty() {
                text.push_str("; not ");
                text.push_str(&rules::listing(&missing, 4));
            }
            draft.says.push(text);
        }
        for one in reading.not_read.iter().take(3) {
            let of = self.basis.view.thing_of(&one.device_id);
            Self::offer(&mut draft, Do::Read, format!("Read {}", one.name), &of);
        }
        self.done(draft, target)
    }

    /// What the network of an address is noted for: said where nothing better
    /// is known, and no place.
    pub fn hint(row: &mut Where, cidr: &str, site: &str) {
        if row.place.is_none() && !matches!(row.word, Word::Which | Word::NoSuch) {
            row.text.push_str(&format!(
                " Its network, {cidr}, is noted for {}.",
                one_line(site)
            ));
        }
    }
}

fn view_name(judge: &Judge<'_>, of: &Ref) -> String {
    judge.basis.view.name(of)
}

fn said_port(port: &str) -> String {
    if port.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("port {port}")
    } else {
        nocturne_drivers::ifname::short(port)
    }
}

fn number(n: usize) -> String {
    match n {
        2 => "Two".into(),
        3 => "Three".into(),
        4 => "Four".into(),
        n => n.to_string(),
    }
}

fn names_of(maybe: &[Maybe]) -> String {
    let names: Vec<String> = maybe.iter().map(|one| one.name.clone()).collect();
    either(&names)
}

/// "A", "A or B", "A, B or 3 more".
fn either(all: &[String]) -> String {
    listed(all, "or")
}

fn listed(all: &[String], word: &str) -> String {
    const MOST: usize = 4;
    let mut names: Vec<String> = all.iter().take(MOST).cloned().collect();
    if all.len() > MOST {
        names.push(format!("{} more", all.len() - MOST));
    }
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} {word} {last}", rest.join(", ")),
        _ => names.concat(),
    }
}

fn sentence(says: &[String]) -> String {
    says.iter()
        .map(|one| {
            if one.ends_with(['?', '.']) {
                one.clone()
            } else {
                format!("{one}.")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
