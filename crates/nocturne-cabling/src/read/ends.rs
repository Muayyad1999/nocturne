//! What is plugged into what: the ends of a cable as people write them, and
//! the cable between them beside the one that is there.

use crate::ident::{Miss, Names, Ref, RefKind, Side, Wanted, find, find_ports, fold, same_name};
use crate::model::{Cable, CableKind, End as Written, GearKind, Look};
use crate::op::{
    CableOp, Connect, GearOp, MoveEnd, OnTaken, Op, OutOfSight, Said, SaveCable, SaveGear, Set,
    Side as OpSide, Which,
};
use crate::range::{self, Order};
use crate::rules::{Code, clean_name};

use super::asks::{NEW, NONE};
use super::cell::{cable_type, colour, length_mm, one_line, was_a_port};
use super::lexicon::{kind_by_name, thing_kind};
use super::places::{Got, Spot};
use super::reader::{Beside, Item, Reader, Work};
use super::role::Plain;
use super::things::{One, Who};
use super::types::{Free, Pair, Question, Shared};

/// One end of a cable, or as many as there are ports.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum End {
    Ports {
        who: Who,
        side: Side,
        /// As they are kept, for a thing that is there; as they were typed for
        /// one the list makes.
        ports: Vec<String>,
    },
    /// It goes there, and nobody says into which port.
    Thing(Who),
    /// It goes out of sight.
    Words { text: String, place: Option<Spot> },
}

/// The answer that the last word of a name is its port.
const PORT: &str = "port";

/// What becomes of a name that nothing has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Otherwise {
    /// It is asked whether it is to be written down.
    Ask(GearKind),
    /// It is written down as this, and shown.
    Make(GearKind),
}

impl End {
    fn who(&self) -> Option<&Who> {
        match self {
            End::Ports { who, .. } | End::Thing(who) => Some(who),
            End::Words { .. } => None,
        }
    }

    fn count(&self) -> usize {
        match self {
            End::Ports { ports, .. } => ports.len(),
            _ => 1,
        }
    }

    /// The i-th port, where it is one of a thing that is there.
    fn port(&self, i: usize) -> Option<Ref> {
        match self {
            End::Ports {
                who: Who::There(of),
                side,
                ports,
            } => Some(Ref::port(of, *side, &ports[i])),
            _ => None,
        }
    }

    pub fn on(self, side: Side) -> End {
        match self {
            End::Ports { who, ports, .. } => End::Ports { who, side, ports },
            other => other,
        }
    }
}

/// An item that stands for an end, and one for its port.
#[derive(Clone, Copy, Debug)]
pub(super) struct Cells<'t> {
    pub cell: usize,
    pub text: &'t str,
    pub port: Option<(usize, &'t str)>,
}

/// The question whether the numbers behind a name are its ports.
fn its_ports(thing: &str) -> String {
    format!("ports:{}", fold(thing).key)
}

/// Its ports are counted from one, and people write the number behind it.
fn has_numbered_ports(kind: GearKind) -> bool {
    matches!(
        kind,
        GearKind::Panel
            | GearKind::Switch
            | GearKind::UnmanagedSwitch
            | GearKind::Router
            | GearKind::Firewall
    )
}

/// `Panel A`, `SW-9` and `PP-HALL` are names, and a number behind them is
/// something else. `Patch panel` and `Core switch` are words: with a number
/// behind them they are one.
fn has_a_name_of_its_own(text: &str) -> bool {
    let last = text.split_whitespace().next_back().unwrap_or_default();
    last.chars().count() == 1
        || last
            .chars()
            .any(|ch| ch.is_numeric() || matches!(ch, '-' | '_'))
}

impl Reader<'_> {
    /// The thing and the ports that a text means, or a text and its port.
    pub fn end(&mut self, work: &mut Work, at: Cells<'_>, otherwise: Otherwise) -> Got<End> {
        let text = one_line(at.text);
        let Some((port_cell, port)) = at.port else {
            return self.end_in_one(work, at.cell, &text, otherwise);
        };
        let who = match self.named(work, at.cell, &text, otherwise) {
            Got::Is(End::Thing(who)) => who,
            other => return other,
        };
        self.with_ports(work, port_cell, who, port, Side::Front)
    }

    /// `SW-CORE Gi1/0/5`, `Panel A 12 rear`, or a thing alone.
    fn end_in_one(
        &mut self,
        work: &mut Work,
        cell: usize,
        text: &str,
        otherwise: Otherwise,
    ) -> Got<End> {
        match find_ports(self.near, text, self.wanted(None)) {
            Ok(all) => {
                let [one] = all.as_slice() else {
                    return Got::Not(format!("“{text}” names several things."));
                };
                let who = Who::There(one.gear.of.clone());
                let end = if one.ports.is_empty() {
                    End::Thing(who)
                } else {
                    End::Ports {
                        who,
                        side: one.side,
                        ports: one.ports.iter().map(|port| port.key.clone()).collect(),
                    }
                };
                work.means(cell, self.shown_end(&end), Some(one.gear.of.clone()));
                Got::Is(end)
            }
            Err(Miss::NoPort { gear, .. } | Miss::SeveralPorts { gear, .. }) => {
                // The thing is right, so what follows its name is the port.
                let port = text
                    .char_indices()
                    .filter(|(_, ch)| ch.is_whitespace() || *ch == ':')
                    .find_map(|(at, ch)| {
                        let found = find(self.near, &text[..at], self.wanted(None)).ok()?;
                        (found.of == gear).then(|| text[at + ch.len_utf8()..].trim().to_owned())
                    });
                match port {
                    Some(port) => self.with_ports(work, cell, Who::There(gear), &port, Side::Front),
                    None => Got::Not(format!("“{text}” names no port.")),
                }
            }
            Err(Miss::Not(why)) => Got::Not(format!("“{text}”: {why}.")),
            Err(Miss::Nothing { .. } | Miss::Several { .. }) => {
                // What the list itself makes, with a port behind it.
                for (at, ch) in text
                    .char_indices()
                    .rev()
                    .filter(|(_, ch)| ch.is_whitespace() || *ch == ':')
                {
                    let (thing, port) = (&text[..at], text[at + ch.len_utf8()..].trim());
                    if port.is_empty() || !self.is_made(thing) || self.is_made(text) {
                        continue;
                    }
                    let Got::Is(End::Thing(who)) = self.named(work, cell, thing, otherwise) else {
                        break;
                    };
                    let ask = its_ports(thing);
                    if self.asks.also(&ask, work.n) {
                        work.asked(Some(cell), &ask);
                    }
                    return self.with_ports(work, cell, who, port, Side::Front);
                }
                // `SW-NEW Gi1/0/5`: a name that nothing has, and a port.
                if let Some((thing, port)) = text.rsplit_once(char::is_whitespace)
                    && super::profile::is_port(port)
                    && !thing.trim().is_empty()
                {
                    return match self.named(work, cell, thing.trim(), otherwise) {
                        Got::Is(End::Thing(who)) => {
                            self.with_ports(work, cell, who, port, Side::Front)
                        }
                        other => other,
                    };
                }
                // `UM-NEW 1` is a thing, or the first port of one.
                let port = text
                    .rsplit_once(char::is_whitespace)
                    .filter(|(_, port)| port.chars().all(|ch| ch.is_ascii_digit()));
                self.named_or(work, cell, text, otherwise, port)
            }
        }
    }

    fn is_made(&self, name: &str) -> bool {
        fold(name)
            .keys()
            .any(|key| self.made.called.contains_key(key))
    }

    /// One thing by its name, without a port.
    fn named(
        &mut self,
        work: &mut Work,
        cell: usize,
        text: &str,
        otherwise: Otherwise,
    ) -> Got<End> {
        self.named_or(work, cell, text, otherwise, None)
    }

    /// The same, where the last word can be its port after all.
    fn named_or(
        &mut self,
        work: &mut Work,
        cell: usize,
        text: &str,
        otherwise: Otherwise,
        port: Option<(&str, &str)>,
    ) -> Got<End> {
        let near = match find(self.near, text, self.wanted(None)) {
            Ok(found) => {
                work.means(cell, self.near.name(&found.of), Some(found.of.clone()));
                return Got::Is(End::Thing(Who::There(found.of)));
            }
            Err(Miss::Nothing { near, .. }) => near,
            Err(Miss::Several { among, .. }) => {
                let ask = format!("thing:{}", fold(text).key);
                let column = work.cells[cell].column;
                let records = self.around.records;
                let answer = self.asks.ask(self.near, &ask, work.n, || {
                    among
                        .iter()
                        .take(8)
                        .fold(
                            Question::new(format!(
                                "There are {} things called “{text}”. Which is meant?",
                                among.len()
                            ))
                            .about(text, Some(column)),
                            |question, known| {
                                question.or_in(
                                    known.of.to_string(),
                                    records.name(&known.of),
                                    records.line(&known.of),
                                )
                            },
                        )
                        .or(NONE, "Leave it out")
                        .free(Free::Thing)
                });
                work.asked(Some(cell), &ask);
                return self.end_answered(work, cell, answer, text, GearKind::Unknown, None);
            }
            Err(Miss::Not(why)) => return Got::Not(format!("“{text}”: {why}.")),
            Err(Miss::NoPort { .. } | Miss::SeveralPorts { .. }) => return Got::Nothing,
        };
        let made: Vec<String> = fold(text)
            .keys()
            .find_map(|key| self.made.called.get(key).cloned())
            .unwrap_or_default();
        match made.as_slice() {
            [] => {}
            [one] => return Got::Is(End::Thing(self.made_by(work, one))),
            several => {
                // Two boxes of one name: the one in the same place is meant.
                let here = match self.place_of_row(work) {
                    Some(here) => several
                        .iter()
                        .filter(|tmp| self.made.things[*tmp].place.as_ref() == Some(&here))
                        .cloned()
                        .collect::<Vec<_>>(),
                    None => Vec::new(),
                };
                return match here.as_slice() {
                    [one] => Got::Is(End::Thing(self.made_by(work, one))),
                    _ => Got::Not(format!(
                        "{} rows of this list are called “{text}”. Which is meant?",
                        several.len()
                    )),
                };
            }
        }
        // "Room 204" at the other end is no thing.
        if super::layout::is_a_place(self.near, text) {
            let (got, asked) = self.book.way(
                &mut self.asks,
                work.n,
                self.within.as_ref(),
                text,
                Default::default(),
            );
            for ask in &asked {
                work.asked(Some(cell), ask);
            }
            return match got {
                Got::Is(spot) => Got::Is(End::Words {
                    text: text.to_owned(),
                    place: Some(spot),
                }),
                Got::Nothing => Got::Nothing,
                Got::Waits => Got::Waits,
                Got::Not(why) => Got::Not(why),
            };
        }
        let near: Vec<Ref> = near
            .into_iter()
            .map(|known| known.of)
            .filter(|of| self.near.lab(of) == self.lab)
            .collect();
        let usual = match otherwise {
            Otherwise::Ask(kind) | Otherwise::Make(kind) => kind,
        };
        let kind = kind_by_name(text)
            .or_else(|| thing_kind(text))
            .unwrap_or(usual);
        if near.is_empty() && matches!(otherwise, Otherwise::Make(_)) {
            let of_several = port.filter(|(thing, _)| {
                has_numbered_ports(kind) && has_a_name_of_its_own(thing.trim())
            });
            let Some((thing, number)) = of_several else {
                return self.write_down(work, text, kind);
            };
            // Twenty-four rows from "Panel A 1" to "Panel A 24" are one panel.
            let thing = thing.trim();
            let ask = its_ports(thing);
            let column = work.cells[cell].column;
            let answer = self.asks.ask(self.near, &ask, work.n, || {
                Question::new(format!(
                    "Nothing is called “{thing}” yet. What is the number in “{text}”?"
                ))
                .about(text, Some(column))
                .or(
                    PORT,
                    format!(
                        "Its port. “{thing}” is written down as a new {}",
                        kind.label()
                    ),
                )
                .or(NEW, "A part of its name. Each is a thing of its own")
                .or(NONE, "Leave these ends out")
                .taken(PORT)
            });
            work.asked(Some(cell), &ask);
            return self.end_answered(work, cell, answer, text, kind, Some((thing, number)));
        }
        let ask = format!("thing:{}", fold(text).key);
        let column = work.cells[cell].column;
        let records = self.around.records;
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            let names: Vec<String> = near.iter().map(|of| records.name(of)).collect();
            let question = Question::new(if names.is_empty() {
                format!("Nothing is called “{text}” yet.")
            } else {
                format!("Nothing is called “{text}”. Is it {}?", names.join(" or "))
            })
            .about(text, Some(column));
            let question = near
                .iter()
                .fold(question, |question, of| {
                    question.or_in(of.to_string(), records.name(of), records.line(of))
                })
                .or(
                    NEW,
                    format!("Write “{text}” down as a new {}", kind.label()),
                );
            match port {
                Some((thing, port)) => question.or(
                    PORT,
                    format!("Write “{}” down, and this is its port {port}", thing.trim()),
                ),
                None => question,
            }
            .or(NONE, "Leave it out")
            .free(Free::Thing)
        });
        work.asked(Some(cell), &ask);
        self.end_answered(work, cell, answer, text, kind, port)
    }

    fn end_answered(
        &mut self,
        work: &mut Work,
        cell: usize,
        answer: Option<String>,
        text: &str,
        kind: GearKind,
        port: Option<(&str, &str)>,
    ) -> Got<End> {
        let answer = match answer {
            None => return Got::Waits,
            Some(answer) => answer,
        };
        if let Some(of) = Ref::parse(&answer) {
            work.means(cell, self.near.name(&of), Some(of.clone()));
            return Got::Is(End::Thing(Who::There(of)));
        }
        match answer.as_str() {
            NEW => self.write_down(work, text, kind),
            NONE => Got::Nothing,
            PORT => {
                let Some((thing, port)) = port else {
                    return Got::Waits;
                };
                match self.write_down(work, thing.trim(), kind) {
                    Got::Is(End::Thing(who)) => self.with_ports(work, cell, who, port, Side::Front),
                    other => other,
                }
            }
            other => {
                let other = other.trim_start_matches('=').trim();
                match find(self.near, other, self.wanted(None)) {
                    Ok(found) => {
                        work.means(cell, self.near.name(&found.of), Some(found.of.clone()));
                        Got::Is(End::Thing(Who::There(found.of)))
                    }
                    Err(_) => Got::Waits,
                }
            }
        }
    }

    fn place_of_row(&mut self, work: &Work) -> Option<Spot> {
        let mut quiet = Work {
            n: 0,
            section: work.section,
            cells: work.cells.clone(),
            items: work.items.clone(),
            ..Work::default()
        };
        self.place_of(&mut quiet).is()
    }

    /// Something another row makes, or several rows need.
    fn made_by(&self, work: &mut Work, tmp: &str) -> Who {
        if self.shared.contains_key(tmp) {
            work.needs(vec![tmp.to_owned()]);
        } else if self.made.things[tmp].n != work.n && !work.names.iter().any(|name| name == tmp) {
            work.names.push(tmp.to_owned());
        }
        Who::New(tmp.to_owned())
    }

    /// A thing that is only named at the end of a cable.
    pub fn write_down(&mut self, work: &mut Work, text: &str, kind: GearKind) -> Got<End> {
        let name = match clean_name("its name", text) {
            Ok(name) => name,
            Err(problem) => return Got::Not(problem.text),
        };
        let tmp = format!("x{}", self.made.things.len() + 1);
        self.made.add(
            &tmp,
            One {
                name: name.clone(),
                n: 0,
                line: usize::MAX,
                place: None,
            },
        );
        self.shared.insert(
            tmp.clone(),
            Shared {
                tmp: tmp.clone(),
                op: Op::Gear(GearOp::Save(SaveGear {
                    tmp: Some(tmp.clone()),
                    set: Set::new()
                        .with("name", name)
                        .with_some("kind", (kind != GearKind::Unknown).then(|| kind.word())),
                    ..SaveGear::default()
                })),
                needs: Vec::new(),
                quote: Some(text.to_owned()),
            },
        );
        Got::Is(End::Thing(self.made_by(work, &tmp)))
    }

    fn with_ports(
        &mut self,
        work: &mut Work,
        cell: usize,
        who: Who,
        port: &str,
        side: Side,
    ) -> Got<End> {
        let port = one_line(port);
        let of = match &who {
            Who::New(_) => {
                let (port, side) = match port.to_lowercase().strip_suffix(" rear") {
                    Some(rest) => (port[..rest.len()].to_owned(), Side::Rear),
                    None => (port, side),
                };
                let port = port
                    .strip_prefix("Port ")
                    .or_else(|| port.strip_prefix("port "))
                    .unwrap_or(&port);
                return match range::ports(port) {
                    Ok(ports) => Got::Is(End::Ports { who, side, ports }),
                    Err(why) => Got::Not(format!("“{port}”: {why}.")),
                };
            }
            Who::There(of) => of.clone(),
        };
        let (names, lab) = (self.near, self.lab.clone());
        let look = |port: &str| {
            let wanted = Wanted::of(&[RefKind::Gear]).in_lab(lab.as_deref());
            find_ports(names, &format!("{of} {port}"), wanted)
        };
        let mut found = look(&port);
        // `1/5` comes out of a spreadsheet as the fifth of January.
        let mut could_be = Vec::new();
        if found.is_err() {
            could_be = was_a_port(&port);
            could_be.retain(|was| look(was).is_ok());
            if let [was] = could_be.as_slice() {
                found = look(was);
            }
        }
        let (what, miss) = match found {
            Ok(all) => {
                let Some(one) = all.into_iter().next() else {
                    return Got::Nothing;
                };
                let side = if one.side == Side::Rear {
                    Side::Rear
                } else {
                    side
                };
                let end = End::Ports {
                    who,
                    side,
                    ports: one.ports.iter().map(|port| port.key.clone()).collect(),
                };
                if let [only] = one.ports.as_slice() {
                    work.means(cell, only.shown.as_str(), None);
                }
                return Got::Is(end);
            }
            Err(Miss::NoPort { what, has, .. }) => (what, (has, Vec::new())),
            Err(Miss::SeveralPorts { what, among, .. }) => (what, (String::new(), among)),
            Err(Miss::Not(why)) => return Got::Not(format!("“{port}”: {why}.")),
            Err(_) => return Got::Not(format!("“{port}” is no port.")),
        };
        let (has, among) = miss;
        let name = self.near.name(&of);
        let ask = format!("port:{of}:{}", fold(&what).key);
        let column = work.cells[cell].column;
        let answer = self.asks.ask(self.near, &ask, work.n, || {
            let question = Question::new(if among.is_empty() {
                format!("{name} has no port “{what}”. It has {has}.")
            } else {
                format!("{name} has several ports that “{what}” can be. Which is meant?")
            })
            .about(&what, Some(column));
            let question = could_be.iter().fold(question, |question, was| {
                question.or(
                    format!("={was}"),
                    format!("{was}, and the spreadsheet took it for a day"),
                )
            });
            among
                .iter()
                .take(8)
                .fold(question, |question, port| {
                    question.or(format!("={}", port.key), port.shown.clone())
                })
                .or(NONE, format!("Only {name}, without a port"))
                .free(Free::Text)
        });
        work.asked(Some(cell), &ask);
        match answer.as_deref() {
            None => Got::Waits,
            Some(NONE) => Got::Is(End::Thing(who)),
            Some(other) => match look(other.trim_start_matches('=')) {
                Ok(all) => Got::Is(End::Ports {
                    who,
                    side,
                    ports: all
                        .iter()
                        .flat_map(|one| &one.ports)
                        .map(|port| port.key.clone())
                        .collect(),
                }),
                Err(_) => Got::Waits,
            },
        }
    }

    pub fn shown_end(&self, end: &End) -> String {
        let name = |who: &Who| match who {
            Who::There(of) => self.near.name(of),
            Who::New(tmp) => self.made.things[tmp].name.clone(),
        };
        match end {
            End::Ports { who, ports, .. } => match ports.as_slice() {
                [] => name(who),
                [_] => match end.port(0) {
                    Some(port) => self.near.name(&port),
                    None => format!("{} {}", name(who), ports[0]),
                },
                several => format!(
                    "{} {} to {}",
                    name(who),
                    several[0],
                    several[several.len() - 1]
                ),
            },
            End::Thing(who) => name(who),
            End::Words { text, .. } => text.clone(),
        }
    }

    fn one_port(&self, end: &End, i: usize) -> String {
        match end {
            End::Ports { who, ports, .. } => match end.port(i) {
                Some(port) => self.near.name(&port),
                None => match who {
                    Who::New(tmp) => format!("{} {}", self.made.things[tmp].name, ports[i]),
                    Who::There(of) => self.near.name(of),
                },
            },
            _ => self.shown_end(end),
        }
    }

    fn op_side(&self, end: &End, chosen: &[usize]) -> OpSide {
        match end {
            End::Thing(who) => OpSide::Said(who.said()),
            End::Words { text, place } => OpSide::Text(OutOfSight {
                place: place.as_ref().map(|place| self.book.said(place)),
                text: text.clone(),
            }),
            End::Ports { who, side, ports } => {
                let said: Vec<Said> = chosen
                    .iter()
                    .map(|i| match end.port(*i) {
                        Some(port) => Said::from(port),
                        None => {
                            let rear = if *side == Side::Rear { " rear" } else { "" };
                            format!("{} {}{rear}", who.said().0, ports[*i]).into()
                        }
                    })
                    .collect();
                match said.as_slice() {
                    [one] => OpSide::Said(one.clone()),
                    _ => OpSide::Many(said),
                }
            }
        }
    }

    /// What is in a socket already, beside what the list says is in it.
    fn cable_there(&self, a: &End, b: &End, i: usize) -> There {
        let cable = |of: &Ref| {
            self.near
                .row(of)
                .and_then(|row| row.cable().cloned())
                .map(|cable| (of.clone(), cable))
        };
        let records = self.around.records;
        let mut taken = None;
        for (here, other) in [(a, b), (b, a)] {
            let all: Vec<(Ref, Cable)> = match (here.port(i), here) {
                (Some(port), _) => records.in_socket(&port).iter().filter_map(cable).collect(),
                // Without a port it is any cable of the thing that has an end
                // without one, or that goes where this one goes.
                (None, End::Thing(Who::There(of))) => {
                    records.cables(of).iter().filter_map(cable).collect()
                }
                _ => Vec::new(),
            };
            for (of, cable) in all {
                match joins(&cable, here, other, i) {
                    Joins::Whole => return There::Same(of, Box::new(cable)),
                    Joins::ButPort(line, end) => {
                        return There::ButPort(of, Box::new(cable), line, end);
                    }
                    Joins::No if here.port(i).is_some() && taken.is_none() => {
                        let port = here.port(i);
                        let far = cable
                            .ends()
                            .filter(|(_, _, end)| end.port() != port.as_ref())
                            .map(|(_, _, end)| match end {
                                Written::Port { port } => self.near.name(port),
                                Written::Gear { gear } => self.near.name(gear),
                                Written::Text { text, .. } => text.clone(),
                            })
                            .next();
                        taken = Some(far.unwrap_or_else(|| "another cable".into()));
                    }
                    Joins::No => {}
                }
            }
        }
        taken.map_or(There::Free, There::Taken)
    }

    /// From one end to the other. `cell` is where it stands that it is so.
    pub fn plug(
        &mut self,
        work: &mut Work,
        item: &Item,
        a: &End,
        b: &End,
        kind: CableKind,
        with_look: bool,
    ) {
        let order = self.choices.order;
        let count = match (a, b) {
            (End::Ports { .. }, End::Ports { .. }) if a.count() != b.count() => {
                work.stop(
                    Code::CountsDiffer,
                    format!(
                        "{} ports on one side, {} on the other.",
                        a.count(),
                        b.count()
                    ),
                );
                return;
            }
            (End::Words { .. }, End::Words { .. }) => {
                work.stop(
                    Code::NotFound,
                    "Neither end is a thing that is written down.",
                );
                return;
            }
            _ => a.count().max(b.count()),
        };
        if count > 1 && (a.count() == 1 || b.count() == 1) {
            work.stop(
                Code::CountsDiffer,
                format!("{count} ports on one side, and only one end on the other."),
            );
            return;
        }
        let ordered = order.of_a(count);
        let a = match a {
            End::Ports { who, side, ports } if order != Order::Straight => End::Ports {
                who: who.clone(),
                side: *side,
                ports: ordered.iter().map(|i| ports[*i].clone()).collect(),
            },
            other => other.clone(),
        };
        let mut free = Vec::new();
        let mut moved = Vec::new();
        for i in 0..count {
            let there = self.cable_there(&a, b, i);
            let mut pair = Pair {
                a: self.one_port(&a, i),
                b: self.one_port(b, i),
                taken: None,
            };
            match there {
                There::Free => free.push(i),
                There::Same(of, cable) => {
                    if with_look {
                        self.look_of(work, &of, &cable);
                    }
                }
                There::ButPort(of, cable, line, which) => {
                    let end = if which.1 { b } else { &a };
                    work.after.push(Op::Cable(CableOp::MoveEnd(MoveEnd {
                        of: (&of).into(),
                        rev: None,
                        line: (cable.lines.len() > 1).then_some(line),
                        end: which.0,
                        to: self.op_side(end, &[i]),
                    })));
                    work.say
                        .push(format!("its port, {}", self.one_port(end, i)));
                    if with_look {
                        self.look_of(work, &of, &cable);
                    }
                }
                There::Taken(far) => {
                    if self.beside(work, item, Beside::Other(far.clone())) {
                        moved.push(i);
                    }
                    pair.taken = Some(far);
                }
            }
            if count > 1 {
                work.pairs.push(pair);
            }
        }
        for (chosen, on_taken) in [(free, OnTaken::Refuse), (moved, OnTaken::Move)] {
            if chosen.is_empty() {
                continue;
            }
            let mut cable = Set::new();
            if kind != CableKind::Cord {
                cable = cable.with("kind", serde_json::to_value(kind).unwrap_or_default());
            }
            if with_look {
                let look = self.cable_fields(work, None);
                // One number is one cable's.
                let number = look.get("number").cloned().filter(|_| chosen.len() == 1);
                for (field, value) in look.0 {
                    if field != "number" {
                        cable = cable.with(&field, value);
                    }
                }
                cable = cable.with_some("number", number);
            }
            work.after.push(Op::Cable(CableOp::Connect(Connect {
                a: self.op_side(&a, &chosen),
                b: self.op_side(b, &chosen),
                order: Order::Straight,
                cable,
                tmp: None,
                on_taken,
            })));
            work.say.push(if chosen.len() > 1 {
                format!("{} cables", chosen.len())
            } else {
                format!(
                    "{} to {}",
                    self.one_port(&a, chosen[0]),
                    self.one_port(b, chosen[0])
                )
            });
        }
    }

    fn look_of(&mut self, work: &mut Work, of: &Ref, cable: &Cable) {
        let set = self.cable_fields(work, Some(cable));
        if set.is_empty() {
            return;
        }
        work.say.push("what is known of its cable".into());
        work.after.push(Op::Cable(CableOp::Save(SaveCable {
            of: of.into(),
            rev: None,
            set,
        })));
    }

    /// What the columns of a cable say of it, beside what is there.
    pub fn cable_fields(&mut self, work: &mut Work, now: Option<&Cable>) -> Set {
        let blank = Cable::default();
        let now = now.unwrap_or(&blank);
        let look = now.look.clone().unwrap_or_default();
        let mut set = self.a_text(
            work,
            Set::new(),
            Plain::Cable,
            "number",
            now.number.clone(),
            false,
        );
        let mut new = serde_json::Map::new();
        if let Some(item) = work.first(Plain::Colour).cloned() {
            let said = colour(&item.text)
                .map_or_else(|| one_line(&item.text).to_lowercase(), str::to_owned);
            let beside = match &look.colour {
                None => Beside::Empty,
                Some(now) if same_name(now, &said) => Beside::Same,
                Some(now) => Beside::Other(now.clone()),
            };
            if said != item.text.trim() {
                work.means(item.cell, said.as_str(), None);
            }
            if self.beside(work, &item, beside) {
                new.insert("colour".into(), said.into());
            }
        }
        if let Some(item) = work.first(Plain::CableType).cloned() {
            let said = cable_type(&item.text).unwrap_or_else(|| one_line(&item.text));
            let beside = match &look.of_type {
                None => Beside::Empty,
                Some(now) if same_name(now, &said) => Beside::Same,
                Some(now) => Beside::Other(now.clone()),
            };
            if self.beside(work, &item, beside) {
                new.insert("type".into(), said.into());
            }
        }
        if let Some(item) = work.first(Plain::Length).cloned() {
            let unit = self.columns.all[item.column as usize].unit.clone();
            match length_mm(&item.text, unit.as_deref()) {
                Some(mm) => {
                    let beside = match look.length_mm {
                        None => Beside::Empty,
                        Some(now) if now == mm => Beside::Same,
                        Some(now) => Beside::Other(format!("{} m", f64::from(now) / 1_000.0)),
                    };
                    if self.beside(work, &item, beside) {
                        new.insert("length_mm".into(), mm.into());
                    }
                }
                None => work.wrong(
                    item.cell,
                    "How long is that? Write it with its unit: 1.5 m.",
                ),
            }
        }
        if !new.is_empty() {
            set = set.with("look", new);
        }
        if self.columns.about == super::role::About::Cables {
            set = self.notes(work, set, now.rec.notes.as_deref());
            set = self.a_text(work, set, Plain::Code, "code", now.rec.code.clone(), false);
        }
        set
    }

    /// The cable of a row about a thing: what that hangs on.
    pub fn hangs_on(&mut self, work: &mut Work, who: &Who) {
        let port = work.first(Plain::HangsOnPort).cloned();
        let Some(item) = work.first(Plain::HangsOn).cloned() else {
            if let Some(port) = port {
                work.wrong(port.cell, "On which switch is this port?");
            }
            return;
        };
        let cells = Cells {
            cell: item.cell,
            text: &item.text,
            port: port.as_ref().map(|port| (port.cell, port.text.as_str())),
        };
        let far = match self.end(work, cells, Otherwise::Ask(GearKind::Switch)) {
            Got::Is(far) => far,
            Got::Nothing => return,
            Got::Waits => {
                work.waits = true;
                return;
            }
            Got::Not(why) => {
                work.wrong(item.cell, why);
                return;
            }
        };
        if far.who() == Some(who) {
            work.wrong(item.cell, "It cannot hang on itself.");
            return;
        }
        let near = match work.first(Plain::OwnPort).cloned() {
            None => End::Thing(who.clone()),
            Some(own) => match self.with_ports(work, own.cell, who.clone(), &own.text, Side::Front)
            {
                Got::Is(end) => end,
                Got::Waits => {
                    work.waits = true;
                    return;
                }
                Got::Not(why) => {
                    work.wrong(own.cell, why);
                    End::Thing(who.clone())
                }
                Got::Nothing => End::Thing(who.clone()),
            },
        };
        self.plug(work, &item, &far, &near, CableKind::Cord, true);
    }

    /// A row of a list of cables.
    pub fn cable_row(&mut self, work: &mut Work) {
        let mut stops: Vec<(Item, End)> = Vec::new();
        for (plain, port, kind) in [
            (Plain::From, Plain::FromPort, GearKind::Unknown),
            (Plain::Panel, Plain::PanelPort, GearKind::Panel),
            (Plain::Jack, Plain::Jack, GearKind::JackPlate),
            (Plain::To, Plain::ToPort, GearKind::Unknown),
        ] {
            let Some(item) = work.first(plain).cloned() else {
                continue;
            };
            let port = work.first(port).cloned().filter(|_| port != plain);
            let cells = Cells {
                cell: item.cell,
                text: &item.text,
                port: port.as_ref().map(|port| (port.cell, port.text.as_str())),
            };
            match self.end(work, cells, Otherwise::Make(kind)) {
                Got::Is(end) => stops.push((item, end)),
                Got::Nothing => {
                    work.say.push("left out, as you said".into());
                    return;
                }
                Got::Waits => work.waits = true,
                Got::Not(why) => {
                    work.wrong(item.cell, why.clone());
                    work.stop(Code::NotFound, why);
                }
            }
        }
        if work.waits || work.problems.iter().any(crate::rules::Problem::stops) {
            return;
        }
        if stops.len() < 2 {
            work.stop(
                Code::NotFound,
                "A cable has two ends, and only one is named here.",
            );
            return;
        }
        self.through(work, &stops, true);
    }

    /// From stop to stop: a panel is entered at the front and left at the
    /// rear, a jack the other way round.
    fn through(&mut self, work: &mut Work, stops: &[(Item, End)], with_look: bool) {
        let before = work.after.len();
        for (i, two) in stops.windows(2).enumerate() {
            let (item, a) = &two[0];
            let (_, b) = &two[1];
            // Every second one is behind the panel, in the wall.
            let is_behind = i % 2 == 1;
            let (a, b) = if is_behind {
                let last = i + 2 == stops.len() && !self.is_passive(b);
                let b = if last {
                    b.clone()
                } else {
                    b.clone().on(Side::Rear)
                };
                (a.clone().on(Side::Rear), b)
            } else {
                (a.clone(), b.clone())
            };
            let kind = if is_behind {
                CableKind::Fixed
            } else {
                CableKind::Cord
            };
            self.plug(work, item, &a, &b, kind, with_look && i == 0);
        }
        work.new |= work.after[before..]
            .iter()
            .any(|op| matches!(op, Op::Cable(CableOp::Connect(_))));
    }

    fn is_passive(&self, end: &End) -> bool {
        let kind = match end.who() {
            Some(Who::There(of)) => self.around.records.kind(of),
            Some(Who::New(tmp)) => self
                .shared
                .get(tmp)
                .and_then(|shared| match &shared.op {
                    Op::Gear(GearOp::Save(save)) => {
                        save.set.text("kind").and_then(GearKind::from_word)
                    }
                    _ => None,
                })
                .unwrap_or_default(),
            None => return false,
        };
        matches!(kind, GearKind::Panel | GearKind::JackPlate)
    }

    /// `SW-B2 1-24 to Panel A 1-24 blue 1m`
    pub fn connect_line(&mut self, work: &mut Work) {
        let cell = 0;
        let Some(text) = work.items.first().map(|item| item.text.clone()) else {
            return;
        };
        let Some(way) = super::line::way(&text) else {
            work.stop(
                Code::NotFound,
                "This line does not say from where to where: SW-B2 1-24 to Panel A 1-24.",
            );
            return;
        };
        let mut stops = Vec::new();
        for (i, stop) in way.stops.iter().enumerate() {
            let usual = kind_by_name(stop)
                .or_else(|| thing_kind(stop))
                .unwrap_or_default();
            let item = Item {
                cell,
                column: 0,
                role: Plain::From.into(),
                text: stop.clone(),
            };
            let cells = Cells {
                cell,
                text: stop,
                port: None,
            };
            // What a line names is mostly there, so a slip is asked about.
            match self.end(work, cells, Otherwise::Ask(usual)) {
                Got::Is(end) => stops.push((item, end)),
                Got::Nothing => {
                    work.say.push(format!("“{}” is left out", way.stops[i]));
                    return;
                }
                Got::Waits => work.waits = true,
                Got::Not(why) => {
                    work.stop(Code::NotFound, why);
                    return;
                }
            }
        }
        // A cell of a whole line means no single thing.
        if let Some(cell) = work.cells.get_mut(cell) {
            cell.means = None;
            cell.of = None;
        }
        if work.waits {
            return;
        }
        let looks = Look {
            colour: way.colour,
            of_type: way.cable_type,
            length_mm: way.length_mm,
            width_mm: None,
        };
        let before = work.after.len();
        self.through(work, &stops, false);
        if looks != Look::default()
            && let Some(Op::Cable(CableOp::Connect(first))) = work.after.get_mut(before)
        {
            first.cable = first
                .cable
                .clone()
                .with("look", serde_json::to_value(&looks).unwrap_or_default());
        }
    }

    /// A row about ports: what is written on them.
    pub fn port_row(&mut self, work: &mut Work) {
        let Some(item) = work.first(Plain::Thing).cloned() else {
            work.stop(Code::NotFound, "Of which thing is this port?");
            return;
        };
        let port = work.first(Plain::Port).cloned();
        let cells = Cells {
            cell: item.cell,
            text: &item.text,
            port: port.as_ref().map(|port| (port.cell, port.text.as_str())),
        };
        let end = match self.end(work, cells, Otherwise::Ask(GearKind::Switch)) {
            Got::Is(end) => end,
            Got::Nothing => return,
            Got::Waits => {
                work.waits = true;
                return;
            }
            Got::Not(why) => {
                work.wrong(
                    port.as_ref().map_or(item.cell, |port| port.cell),
                    why.clone(),
                );
                work.stop(Code::NoSuchPort, why);
                return;
            }
        };
        let End::Ports { ports, .. } = &end else {
            work.stop(Code::NoSuchPort, "Which of its ports? The row names none.");
            return;
        };
        let ports = ports.len();
        self.write_ports(work, &end, ports);
    }

    /// The same words on each of these ports, as far as nothing else stands
    /// there.
    pub fn write_ports(&mut self, work: &mut Work, end: &End, count: usize) {
        let mut groups: Vec<(Set, Vec<usize>)> = Vec::new();
        for i in 0..count {
            let now = end
                .port(i)
                .and_then(|port| self.near.row(&port))
                .and_then(|row| match &row.body {
                    crate::model::Body::Port(port) => Some(port.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            let mut set = self.a_text(
                work,
                Set::new(),
                Plain::Label,
                "label",
                now.label.clone(),
                false,
            );
            set = self.a_text(work, set, Plain::Sits, "sits", now.sits.clone(), false);
            if let Some(item) = work.first(Plain::Vlan).cloned() {
                match super::cell::vlan(&item.text) {
                    Some(vlan) => {
                        let beside = match now.vlan {
                            None => Beside::Empty,
                            Some(now) if now == vlan => Beside::Same,
                            Some(now) => Beside::Other(now.to_string()),
                        };
                        if self.beside(work, &item, beside) {
                            set = set.with("vlan", vlan);
                        }
                    }
                    None => work.wrong(item.cell, "This is no number of one VLAN."),
                }
            }
            set = self.mark(work, set, now.mark);
            set = self.notes(work, set, now.notes.as_deref());
            set = self.uses(work, set, now.use_for.as_deref());
            set = self.own_fields(work, set, &now.fields);
            if set.is_empty() {
                continue;
            }
            match groups.iter_mut().find(|(other, _)| *other == set) {
                Some((_, ports)) => ports.push(i),
                None => groups.push((set, vec![i])),
            }
        }
        for (set, ports) in groups {
            work.say.push(format!(
                "writes on {}",
                match ports.as_slice() {
                    [one] => self.one_port(end, *one),
                    several => format!("{} ports", several.len()),
                }
            ));
            work.after
                .push(Op::Port(crate::op::PortOp::Write(crate::op::WritePorts {
                    ports: self.op_side(end, &ports),
                    set,
                    rev: None,
                })));
        }
    }

    fn mark(&mut self, work: &mut Work, set: Set, now: Option<crate::model::PortMark>) -> Set {
        use crate::model::PortMark;
        let Some(item) = work.first(Plain::Mark).cloned() else {
            return set;
        };
        let words = |mark: PortMark| match mark {
            PortMark::Reserved => ("reserved", "Reserved"),
            PortMark::Broken => ("broken", "Broken"),
            PortMark::Occupied => ("occupied", "In use, and nobody knows by what"),
            PortMark::Empty => ("empty", "Free"),
        };
        const ALL: [PortMark; 4] = [
            PortMark::Reserved,
            PortMark::Broken,
            PortMark::Occupied,
            PortMark::Empty,
        ];
        let said = one_line(&item.text);
        let mark = match fold(&said).key.as_str() {
            "reserved" | "reserviert" | "reserve" | "reservado" | "محجوز" => {
                Some(PortMark::Reserved)
            }
            "broken" | "defective" | "faulty" | "dead" | "bad" | "defekt" | "kaputt"
            | "enpanne" | "roto" | "عطلان" | "تالف" => Some(PortMark::Broken),
            "free" | "empty" | "unused" | "available" | "frei" | "leer" | "libre" | "فارغ"
            | "شاغر" => Some(PortMark::Empty),
            "used" | "inuse" | "occupied" | "taken" | "belegt" | "occupe" | "ocupado"
            | "مستخدم" => Some(PortMark::Occupied),
            // What a device says of itself is asked of the device.
            "up" | "down" | "connected" | "notconnect" | "disabled" | "enabled" | "active"
            | "inactive" => {
                work.means(item.cell, "what the device says itself, not written", None);
                return set;
            }
            _ => {
                let ask = format!("mark:{}", fold(&said).key);
                let answer = self.asks.ask(self.near, &ask, work.n, || {
                    ALL.into_iter()
                        .fold(
                            Question::new(format!("What does “{said}” say of a port?"))
                                .about(&said, Some(item.column)),
                            |question, mark| question.or(words(mark).0, words(mark).1),
                        )
                        .or(NONE, "Leave it out")
                        .taken(NONE)
                });
                work.asked(Some(item.cell), &ask);
                ALL.into_iter()
                    .find(|mark| Some(words(*mark).0) == answer.as_deref())
            }
        };
        let Some(mark) = mark else { return set };
        let beside = match now {
            None => Beside::Empty,
            Some(now) if now == mark => Beside::Same,
            Some(now) => Beside::Other(words(now).1.into()),
        };
        if self.beside(work, &item, beside) {
            set.with("mark", words(mark).0)
        } else {
            set
        }
    }

    /// A row about a jack in the wall: the jack, the panel port behind it, and
    /// the switch in front of that.
    pub fn jack_row(&mut self, work: &mut Work) {
        let Some(item) = work.first(Plain::Jack).cloned() else {
            work.stop(Code::NoName, "Which jack? The row names none.");
            return;
        };
        let place = match self.place_of(work) {
            Got::Waits => {
                work.waits = true;
                return;
            }
            Got::Not(why) => {
                work.stop(Code::NotFound, why);
                return;
            }
            got => got.is(),
        };
        let name = one_line(&item.text);
        let near = match &place {
            Some(Spot::There(of)) => Some(of.clone()),
            _ => None,
        };
        let wanted = self.wanted(near.as_ref());
        let jack = match find(self.near, &name, wanted) {
            Ok(found) => {
                work.means(item.cell, self.near.name(&found.of), Some(found.of.clone()));
                Who::There(found.of)
            }
            Err(Miss::Not(why)) => {
                work.stop(Code::Range, format!("“{name}”: {why}."));
                return;
            }
            Err(Miss::Several { .. }) => {
                work.stop(
                    Code::Several,
                    format!("Several things are called “{name}”. Say in which room it is."),
                );
                return;
            }
            Err(_) if self.is_made(&name) => {
                let tmp = self
                    .made
                    .called
                    .get(&fold(&name).key)
                    .and_then(|all| all.iter().find(|tmp| self.made.things[*tmp].place == place))
                    .cloned();
                match tmp {
                    Some(tmp) => self.made_by(work, &tmp),
                    None => self.new_jack(work, &name, place.as_ref()),
                }
            }
            Err(_) => self.new_jack(work, &name, place.as_ref()),
        };
        if let (Who::There(of), Some(place)) = (&jack, &place) {
            let was = self.near.inside(of).map(Spot::There);
            let first = [Plain::Room, Plain::Place, Plain::Closet]
                .into_iter()
                .find_map(|plain| work.first(plain).cloned());
            let beside = match &was {
                None => Beside::Empty,
                Some(was) if was == place || self.book.up(was).contains(place) => Beside::Same,
                Some(was) => Beside::Other(self.book.path(was)),
            };
            let write = match first {
                Some(item) => self.beside(work, &item, beside),
                None => beside == Beside::Empty,
            };
            if write {
                work.needs(self.book.needs(place));
                let said = self.book.said(place);
                work.ops.push(Op::Gear(GearOp::Put(crate::op::PutGear {
                    of: of.into(),
                    rev: None,
                    place: Some(said),
                    at: None,
                    nowhere: None,
                })));
                work.say.push(format!("goes to {}", self.book.name(place)));
            }
        }
        let socket = End::Ports {
            who: jack.clone(),
            side: Side::Front,
            ports: vec!["1".into()],
        };
        self.write_ports(work, &socket, 1);
        let panel = self.optional_end(work, Plain::Panel, Plain::PanelPort, GearKind::Panel);
        let from = self.optional_end(work, Plain::From, Plain::FromPort, GearKind::Switch);
        if work.waits {
            return;
        }
        if let Some((item, panel)) = &panel {
            let item = item.clone();
            self.plug(
                work,
                &item,
                &panel.clone().on(Side::Rear),
                &socket.clone().on(Side::Rear),
                CableKind::Fixed,
                true,
            );
        }
        if let Some((item, from)) = from {
            // Without a panel the cord goes to the jack's own line.
            let to = match panel {
                Some((_, panel)) => panel,
                None => socket.on(Side::Rear),
            };
            self.plug(work, &item, &from, &to, CableKind::Cord, false);
        }
    }

    fn new_jack(&mut self, work: &mut Work, name: &str, place: Option<&Spot>) -> Who {
        let tmp = format!("g{}", self.made.things.len() + 1);
        self.made.add(
            &tmp,
            One {
                name: name.to_owned(),
                n: work.n,
                line: usize::MAX,
                place: place.cloned(),
            },
        );
        let who = Who::New(tmp);
        let mut set = Set::new()
            .with("name", name)
            .with("kind", GearKind::JackPlate.word())
            .with("ports", "1");
        if let Some(place) = place {
            work.needs(self.book.needs(place));
            set = set.with("place", self.book.said(place).0);
            if let Some(spot) = work.text(Plain::Spot) {
                set = set.with("at", serde_json::json!({ "spot": one_line(spot) }));
            }
        }
        work.ops.push(super::things::save(&who, true, set));
        work.new = true;
        work.say.push(match place {
            Some(place) => format!("New wall plate in {}", self.book.name(place)),
            None => "New wall plate".into(),
        });
        who
    }

    fn optional_end(
        &mut self,
        work: &mut Work,
        plain: Plain,
        port: Plain,
        kind: GearKind,
    ) -> Option<(Item, End)> {
        let port = work.first(port).cloned();
        let Some(item) = work.first(plain).cloned() else {
            if let Some(port) = port {
                work.wrong(port.cell, "Of which thing is this port?");
            }
            return None;
        };
        let cells = Cells {
            cell: item.cell,
            text: &item.text,
            port: port.as_ref().map(|port| (port.cell, port.text.as_str())),
        };
        match self.end(work, cells, Otherwise::Make(kind)) {
            Got::Is(end) => Some((item, end)),
            Got::Nothing => None,
            Got::Waits => {
                work.waits = true;
                None
            }
            Got::Not(why) => {
                work.wrong(item.cell, why);
                None
            }
        }
    }

    /// `SW-B1 42`, for the rack that is read for.
    pub fn unit_line(&mut self, work: &mut Work) {
        let Some(text) = work.items.first().map(|item| item.text.clone()) else {
            return;
        };
        let Some((name, (from, to))) = super::line::in_units(&text) else {
            work.stop(
                Code::WrongValue,
                "What stands in which unit? Write it as SW-B1 42.",
            );
            return;
        };
        let Some(rack) = self.within.clone() else {
            work.stop(Code::NotFound, "In which rack? Choose it first.");
            return;
        };
        let cells = Cells {
            cell: 0,
            text: &name,
            port: None,
        };
        let who = match self.named(work, cells.cell, &name, Otherwise::Ask(GearKind::Unknown)) {
            Got::Is(End::Thing(who)) => who,
            Got::Waits => {
                work.waits = true;
                return;
            }
            Got::Not(why) => {
                work.stop(Code::NotFound, why);
                return;
            }
            _ => {
                work.say.push("left out, as you said".into());
                return;
            }
        };
        let at = match self.in_units(&rack, from, to, None) {
            Ok(at) => at,
            Err(why) => {
                work.stop(Code::WrongValue, why);
                return;
            }
        };
        if let Who::There(of) = &who
            && let Some(Spot::There(was)) = self.near.inside(of).map(Spot::There)
        {
            let now = self
                .near
                .row(of)
                .and_then(|row| row.gear().and_then(|gear| gear.at.clone()));
            if Spot::There(was.clone()) == rack && now.as_ref() == Some(&at) {
                return;
            }
        }
        work.say.push(format!("{name} in unit {from}"));
        work.ops.push(Op::Gear(GearOp::Put(crate::op::PutGear {
            of: who.said(),
            rev: None,
            place: Some(self.book.said(&rack)),
            at: serde_json::to_value(at).ok(),
            nowhere: None,
        })));
    }
}

enum There {
    Free,
    Same(Ref, Box<Cable>),
    /// It goes there, and one of its ports is not known yet: which line, which
    /// end, and whether it is the second of the two that were compared.
    ButPort(Ref, Box<Cable>, u32, (Which, bool)),
    Taken(String),
}

enum Joins {
    Whole,
    ButPort(u32, (Which, bool)),
    No,
}

/// Whether a cable goes from `here` to `other`.
fn joins(cable: &Cable, here: &End, other: &End, i: usize) -> Joins {
    let fits = |written: &Written, end: &End| -> Option<bool> {
        match (written, end) {
            (Written::Port { port }, _) if end.port(i).is_some() => {
                (end.port(i).as_ref() == Some(port)).then_some(true)
            }
            (
                written,
                End::Ports {
                    who: Who::There(of),
                    ..
                },
            ) => (written.gear().as_ref() == Some(of)).then_some(false),
            (written, End::Thing(Who::There(of))) => {
                (written.gear().as_ref() == Some(of)).then_some(true)
            }
            (Written::Text { text, .. }, End::Words { text: said, .. }) => {
                same_name(text, said).then_some(true)
            }
            _ => None,
        }
    };
    for line in &cable.lines {
        let (Some(a), Some(b)) = (&line.a, &line.b) else {
            continue;
        };
        for (one, one_is, two, two_is) in [(a, Which::A, b, Which::B), (b, Which::B, a, Which::A)] {
            match (fits(one, here), fits(two, other)) {
                (Some(true), Some(true)) => return Joins::Whole,
                (Some(true), Some(false)) => return Joins::ButPort(line.n, (two_is, true)),
                (Some(false), Some(true)) => return Joins::ButPort(line.n, (one_is, false)),
                _ => {}
            }
        }
    }
    Joins::No
}
