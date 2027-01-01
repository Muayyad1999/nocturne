//! From what somebody typed to the record it means, and a sentence where that
//! cannot be said.

use nocturne_app::AppError;
use nocturne_cabling::ident::{
    self, Found, Known, Miss, Names, PortsOf, Ref, RefKind, Side, Wanted, guess_kind,
};
use nocturne_cabling::op::{Op, PlaceOp, Said, SavePlace, Set};
use nocturne_cabling::rules::{Candidate, Code, Problem, listing};

use super::{Doing, Stop, stop};
use crate::picture::View;

/// From where a name is said: of two alike the nearer one is meant.
#[derive(Clone, Debug, Default)]
pub(super) struct From {
    pub near: Option<Ref>,
    pub lab: Option<String>,
}

impl Doing<'_> {
    pub(super) fn name(&self, of: &Ref) -> String {
        self.view().name(of)
    }

    /// Everything in the neighbourhood of this record comes first.
    pub(super) fn from(&self, of: &Ref) -> From {
        From {
            near: Some(of.clone()),
            lab: self.view().lab(of),
        }
    }

    /// `tmp:x` as the record it became, and everything else as it was said.
    fn real(&self, said: &Said) -> Result<String, Stop> {
        let Some(rest) = said.tmp() else {
            return Ok(said.as_str().to_owned());
        };
        // `tmp:sw 7` is a port of what is being made.
        let (tmp, port) = match rest.split_once(char::is_whitespace) {
            Some((tmp, port)) => (tmp, Some(port)),
            None => (rest, None),
        };
        match self.made.get(tmp) {
            Some(Some(of)) => Ok(match port {
                Some(port) => format!("{of} {port}"),
                None => of.to_string(),
            }),
            Some(None) => Err(stop(
                Code::NeedsAnother,
                format!("It needs `tmp:{tmp}`, and the operation that makes it is stopped."),
            )),
            None => Err(stop(
                Code::NotFound,
                format!("No earlier operation of this list makes `tmp:{tmp}`."),
            )),
        }
    }

    pub(super) fn one_of(
        &mut self,
        said: &Said,
        kinds: &[RefKind],
        from: &From,
    ) -> Result<Ref, Stop> {
        let text = self.real(said)?;
        let view = self.view();
        let wanted = Wanted::of(kinds)
            .near(from.near.as_ref())
            .in_lab(from.lab.as_deref());
        let found = or_real(wanted, |wanted| ident::find(&view, &text, wanted));
        match found {
            Ok(found) => {
                let others = others(&view, &found);
                self.said.extend(others);
                Ok(found.of)
            }
            Err(miss) => {
                if kinds.contains(&RefKind::Port)
                    && matches!(miss, Miss::Nothing { .. })
                    && let Some(port) = one_port(&view, &text, wanted)
                {
                    return port;
                }
                Err(missed(&view, miss, kinds, wanted))
            }
        }
    }

    pub(super) fn place(&mut self, said: &Said, from: &From) -> Result<Ref, Stop> {
        self.one_of(said, &[RefKind::Place], from)
    }

    pub(super) fn thing(&mut self, said: &Said, from: &From) -> Result<Ref, Stop> {
        self.one_of(said, &[RefKind::Gear], from)
    }

    pub(super) fn contact(&mut self, said: &Said) -> Result<Ref, Stop> {
        self.one_of(said, &[RefKind::Contact], &From::default())
    }

    /// Things, each with the ports that were named of it.
    pub(super) fn ports_of(&mut self, said: &Said, from: &From) -> Result<Vec<PortsOf>, Stop> {
        let text = self.real(said)?;
        let view = self.view();
        let kinds = [RefKind::Gear];
        let wanted = Wanted::of(&kinds)
            .near(from.near.as_ref())
            .in_lab(from.lab.as_deref());
        let found = or_real(wanted, |wanted| ident::find_ports(&view, &text, wanted));
        match found {
            Ok(all) => {
                let others: Vec<Problem> = all
                    .iter()
                    .filter_map(|ports| others(&view, &ports.gear))
                    .collect();
                self.said.extend(others);
                Ok(all)
            }
            Err(miss) => Err(missed(&view, miss, &kinds, wanted)),
        }
    }
}

/// What is asked from within a lab and is not there may be real. Then it is
/// that one which is meant, and at the end of the list somebody is told that
/// the two do not go together, and not that there is no such thing.
fn or_real<'w, T>(
    wanted: Wanted<'w>,
    find: impl Fn(Wanted<'w>) -> Result<T, Miss>,
) -> Result<T, Miss> {
    match find(wanted) {
        Err(miss @ Miss::Nothing { .. }) if wanted.lab.is_some() => {
            find(wanted.in_lab(None)).map_err(|_| miss)
        }
        found => found,
    }
}

/// "There is also an SW-1 in Building C": of two alike one was taken.
fn others(view: &View<'_>, found: &Found) -> Option<Problem> {
    let (by, [first, rest @ ..]) = (found.by.as_ref()?, found.others.as_slice()) else {
        return None;
    };
    let where_it_is = |known: &Known| {
        view.line(known)
            .unwrap_or_else(|| "without a place".to_owned())
    };
    let more = match rest.len() {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    let mut problem = Problem::new(
        Code::OthersToo,
        format!(
            "“{}” is taken as {} ({}). There is also {} ({}){more}.",
            by.text,
            view.name(&found.of),
            where_it_is(by),
            view.name(&first.of),
            where_it_is(first),
        ),
    );
    problem.said = Some(by.text.clone());
    problem.candidates = candidates(view, &found.others);
    Some(problem)
}

pub(crate) fn candidates(view: &View<'_>, known: &[Known]) -> Vec<Candidate> {
    let mut candidates: Vec<Candidate> = Vec::new();
    for known in known {
        if candidates.iter().any(|other| other.of == known.of) {
            continue;
        }
        candidates.push(Candidate {
            of: known.of.clone(),
            name: view.name(&known.of),
            line: view.line(known),
        });
        if candidates.len() == 20 {
            break;
        }
    }
    candidates
}

/// Any of them, in a sentence: "place", "thing or cable".
fn kinds_in_words(kinds: &[RefKind]) -> String {
    let words: Vec<String> = kinds.iter().map(|kind| kind.spoken().to_owned()).collect();
    match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        _ => words.concat(),
    }
}

/// Anything at all by a name, a code, an address or its [`Ref`]: a place, a
/// thing, a cable, a contact, and one port of a thing.
pub(crate) fn any_of(view: &View<'_>, text: &str) -> Result<Ref, Box<Problem>> {
    const KINDS: &[RefKind] = &[
        RefKind::Place,
        RefKind::Gear,
        RefKind::Cable,
        RefKind::Contact,
    ];
    if let Some(of) = Ref::parse(text.trim()) {
        return view.canonical(&of).ok_or_else(|| {
            let mut problem = Problem::new(
                Code::NotFound,
                format!("There is no such {} any more.", of.kind().spoken()),
            );
            problem.said = Some(of.to_string());
            Box::new(problem)
        });
    }
    let wanted = Wanted::of(KINDS);
    let miss = match ident::find(view, text, wanted) {
        Ok(found) => return Ok(found.of),
        Err(miss) => miss,
    };
    if matches!(miss, Miss::Nothing { .. })
        && let Some(port) = one_port(view, text, wanted)
    {
        return port;
    }
    Err(missed(view, miss, KINDS, wanted))
}

/// What is no name of a record may be "SW-1 7": a port has a record only when
/// something is written on it, and is there without.
fn one_port(view: &View<'_>, text: &str, wanted: Wanted<'_>) -> Option<Result<Ref, Box<Problem>>> {
    let things = Wanted {
        kinds: &[RefKind::Gear],
        ..wanted
    };
    match ident::find_ports(view, text, things) {
        Ok(all) => {
            let mut ports = all.iter().flat_map(PortsOf::refs);
            match (ports.next(), ports.next()) {
                (Some(port), None) => Some(Ok(port)),
                _ => None,
            }
        }
        // The thing is there, and what is wrong is its port.
        Err(miss @ (Miss::NoPort { .. } | Miss::SeveralPorts { .. })) => {
            Some(Err(missed(view, miss, things.kinds, things)))
        }
        Err(_) => None,
    }
}

/// One record of these kinds, for whoever is no operation.
pub(crate) fn one_named(
    view: &View<'_>,
    text: &str,
    kinds: &[RefKind],
) -> Result<Ref, Box<Problem>> {
    let wanted = Wanted::of(kinds);
    ident::find(view, text, wanted)
        .map(|found| found.of)
        .map_err(|miss| missed(view, miss, kinds, wanted))
}

/// `not_found`, with a sentence of our own. The one of the core takes the name
/// of a thing and puts "was not found" behind it.
pub(crate) fn not_there(sentence: impl Into<String>) -> AppError {
    AppError::new("not_found", sentence)
}

/// A name that leads nowhere as an error, with what could have been meant in
/// its details.
pub(crate) fn refused(problem: &Problem) -> AppError {
    let text = problem.text.trim_end_matches('.').to_owned();
    let err = if problem.code == Code::NotFound {
        not_there(text)
    } else {
        AppError::invalid(text)
    };
    match serde_json::to_value(problem) {
        Ok(details) => err.with_details(details),
        Err(_) => err,
    }
}

/// A place that is not there, although the way to it is: which part of it is
/// missing, and what would make it.
fn not_made_yet(view: &View<'_>, text: &str, wanted: Wanted<'_>) -> Option<Problem> {
    let path = ident::find_path(view, text, wanted).ok()?;
    let first = path.missing.first()?;
    let above = path.found.map(|found| found.of);
    let kind = guess_kind(
        first,
        above
            .as_ref()
            .and_then(|above| view.place(above))
            .map(|place| place.kind),
    );
    let (text, label) = match &above {
        Some(above) => (
            format!("There is no “{first}” in {}.", view.name(above)),
            format!("Make {first} in {}", view.name(above)),
        ),
        // A closet that is in nothing is a slip, and no new place.
        None if kind.stands_alone() || kind == nocturne_cabling::model::PlaceKind::Site => (
            format!("No place is called “{first}”."),
            format!("Make {first}"),
        ),
        None => return None,
    };
    let mut problem = Problem::new(Code::NotFound, text);
    problem.near = candidates(view, &path.near);
    let set = Set::new()
        .with("name", first.as_str())
        .with_some("parent", above.map(|above| above.to_string()));
    Some(problem.offer(
        label,
        Op::Place(PlaceOp::Save(SavePlace {
            set,
            ..SavePlace::default()
        })),
    ))
}

/// Why nothing was found, as a sentence with what could have been meant.
pub(crate) fn missed(
    view: &View<'_>,
    miss: Miss,
    kinds: &[RefKind],
    wanted: Wanted<'_>,
) -> Box<Problem> {
    let mut problem;
    match miss {
        Miss::Nothing { what, near } => {
            // Something of another kind may well be called that.
            let others: Vec<RefKind> = [RefKind::Place, RefKind::Gear, RefKind::Contact]
                .into_iter()
                .filter(|kind| !kinds.contains(kind))
                .collect();
            let other = ident::find(
                view,
                &what,
                Wanted {
                    kinds: &others,
                    ..wanted
                },
            );
            if let Ok(other) = other {
                problem = Problem::new(
                    Code::NotThat,
                    format!(
                        "“{what}” is a {}, and a {} is meant here.",
                        other.of.kind().spoken(),
                        kinds_in_words(kinds)
                    ),
                );
            } else if let (&[RefKind::Place], Some(missing)) =
                (kinds, not_made_yet(view, &what, wanted))
            {
                problem = missing;
            } else {
                let names: Vec<String> = near
                    .iter()
                    .take(3)
                    .map(|known| known.text.clone())
                    .collect();
                let ask = if names.is_empty() {
                    String::new()
                } else {
                    format!(" {}?", names.join(", "))
                };
                problem = Problem::new(
                    Code::NotFound,
                    format!("No {} is called “{what}”.{ask}", kinds_in_words(kinds)),
                );
                problem.near = candidates(view, &near);
            }
            problem.said = Some(what);
        }
        Miss::Several { what, among } => {
            let candidates = candidates(view, &among);
            problem = Problem::new(
                Code::Several,
                format!(
                    "“{what}” is the name of {}: which one?",
                    super::counted(
                        candidates.len(),
                        kinds.first().map_or("record", |kind| kind.spoken())
                    )
                ),
            );
            problem.candidates = candidates;
            problem.said = Some(what);
        }
        Miss::NoPort { gear, what, has } => {
            problem = Problem::new(
                Code::NoSuchPort,
                format!("{} has no port “{what}”. It has {has}.", view.name(&gear)),
            );
            problem.said = Some(what);
        }
        Miss::SeveralPorts {
            gear,
            what,
            side,
            among,
        } => {
            let names: Vec<String> = among.iter().map(|port| port.shown.clone()).collect();
            problem = Problem::new(
                Code::Several,
                format!(
                    "“{what}” of {} can be {}.",
                    view.name(&gear),
                    listing(&names, 4)
                ),
            );
            problem.candidates = among
                .iter()
                .take(20)
                .map(|port| Candidate {
                    of: Ref::port(&gear, side, &port.key),
                    name: port.shown.clone(),
                    line: None,
                })
                .collect();
            problem.said = Some(what);
        }
        Miss::Not(why) => {
            problem = Problem::new(Code::Range, format!("{why}."));
        }
    }
    Box::new(problem)
}

/// Which side of a port, in words, where that has to be said.
pub(super) fn side_word(side: Side) -> &'static str {
    match side {
        Side::Front => "",
        Side::Rear => " rear",
    }
}
