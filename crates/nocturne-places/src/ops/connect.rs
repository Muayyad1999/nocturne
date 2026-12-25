//! Plugging in: one cord, twenty-four of them, or one with many lines.

use nocturne_app::util::new_id;
use nocturne_cabling::ident::{Names, Ref, RefKind, Side, Socket, Sockets};
use nocturne_cabling::model::{Body, Cable, CableKind, End, Line, MAX_LINES};
use nocturne_cabling::op::{self, Connect, OnTaken, Set};
use nocturne_cabling::range;
use nocturne_cabling::rules::{Code, CordFacts, clean_name, cord, port_marks, touched, voltage};
use serde_json::Value;

use super::names::From;
use super::{Doing, Stop, counted, stop};

impl Doing<'_> {
    pub(super) fn connect(&mut self, op: &Connect) -> Result<Vec<Ref>, Stop> {
        let a = self.ends(&op.a, &From::default())?;
        // The other side is looked for near this one: `Panel A` is the one in
        // the same closet.
        let from = a
            .iter()
            .find_map(End::gear)
            .map(|gear| self.from(&gear))
            .unwrap_or_default();
        let b = self.ends(&op.b, &from)?;
        let pairs = pair_up(a, b, op)?;
        let mut set = self.fields::<Cable>(&op.cable, &from)?;
        if set.get("kind").is_none() {
            // What goes into the back of a panel was laid once and stays.
            let is_rear = |end: &End| {
                end.port()
                    .and_then(Ref::port_parts)
                    .is_some_and(|parts| parts.side == Side::Rear)
            };
            let kind = if pairs.iter().any(|(a, b)| is_rear(a) || is_rear(b)) {
                CableKind::Fixed
            } else {
                CableKind::Cord
            };
            set = set.with("kind", serde_json::to_value(kind).unwrap_or(Value::Null));
        }
        let fields = self.onto(&set, &Cable::default())?;
        for (a, b) in &pairs {
            if a.gear().is_none() && b.gear().is_none() {
                return Err(stop(
                    Code::NotFound,
                    "One end at least has to be at a thing: a cable from nowhere to nowhere is \
                     no record.",
                ));
            }
            if a.port().is_some() && a.port() == b.port() {
                return Err(stop(
                    Code::OneSocket,
                    format!("Both ends would be in {}.", self.view().end(a)),
                ));
            }
        }
        self.worth_saying(&pairs, &fields);
        if pairs.len() > 1 && matches!(fields.kind, CableKind::Trunk | CableKind::Breakout) {
            return self.one_with_many(&pairs, &set).map(|of| vec![of]);
        }
        let numbers = numbers_for(&set, pairs.len())?;
        pairs
            .iter()
            .enumerate()
            .map(|(i, (a, b))| {
                let set = match &numbers {
                    Some(numbers) => set.clone().with("number", numbers[i].as_str()),
                    None => set.clone(),
                };
                self.plug_in(a, b, &set, op.on_taken)
            })
            .collect()
    }

    /// One side, spelled out: ports, things whose port is not known, or a
    /// text.
    pub(super) fn ends(&mut self, side: &op::Side, from: &From) -> Result<Vec<End>, Stop> {
        if let op::Side::Text(text) = side {
            let place = text
                .place
                .as_ref()
                .map(|said| self.place(said, from))
                .transpose()?;
            return Ok(vec![End::Text {
                place,
                text: clean_name("where the cable ends", &text.text)?,
            }]);
        }
        let mut ends = Vec::new();
        for of in self.things_and_ports(side, from)? {
            if of.ports.is_empty() {
                ends.push(End::Gear {
                    gear: of.gear.of.clone(),
                });
            }
            ends.extend(of.refs().map(|port| End::Port { port }));
        }
        if ends.len() > MAX_LINES {
            return Err(stop(
                Code::Range,
                format!(
                    "{} at once; {MAX_LINES} is the most.",
                    counted(ends.len(), "port")
                ),
            ));
        }
        Ok(ends)
    }

    fn plug_in(&mut self, a: &End, b: &End, set: &Set, on_taken: OnTaken) -> Result<Ref, Stop> {
        if let Some((at, n)) = self.already(a, b) {
            return self.say_more(&at, n, a, b, set);
        }
        let there = |end: &End| {
            end.port()
                .and_then(|port| self.draft.records().in_socket(port).first().cloned())
        };
        let (in_a, in_b) = (there(a), there(b));
        match (on_taken, in_a, in_b) {
            // A socket that is taken is said when the whole list is done: a
            // later operation may take the old one out.
            (OnTaken::Refuse, _, _) | (_, None, None) => {
                let mut cable = self.onto(set, &Cable::default())?;
                cable.lines = vec![Line {
                    n: 1,
                    a: Some(a.clone()),
                    b: Some(b.clone()),
                    state: None,
                }];
                self.new_cable(cable, set)
            }
            // Moved over by one port, twenty-four cords are each in the way of
            // the next, and none of them is when all have moved. If one still
            // is then, that is said.
            (_, Some(old), None) | (OnTaken::Move, Some(old), Some(_)) => {
                self.goes_over(&old, a, b, set)
            }
            (_, None, Some(old)) => self.goes_over(&old, b, a, set),
            (OnTaken::Swap, Some(one), Some(other)) if one == other => Err(stop(
                Code::SocketTaken,
                format!(
                    "{} is in both already, on different lines.",
                    super::capital(&self.name(&one))
                ),
            )),
            (OnTaken::Swap, Some(one), Some(other)) => {
                // What was at the far end of the one is now where the other
                // one ends, and the reverse.
                let far = self.far_end(&one, a);
                self.move_far_end(&one, a, Some(b.clone()))?;
                self.replace_end(&other, b, far)?;
                self.describe(&one, set)?;
                Ok(one)
            }
        }
    }

    /// It is that cord, plugged in somewhere else: it stays in `stays`, and
    /// its other end goes to `to`.
    fn goes_over(&mut self, old: &Ref, stays: &End, to: &End, set: &Set) -> Result<Ref, Stop> {
        self.move_far_end(old, stays, Some(to.clone()))?;
        self.describe(old, set)?;
        Ok(old.clone())
    }

    fn describe(&mut self, of: &Ref, set: &Set) -> Result<(), Stop> {
        let mut said = set.clone();
        // Its kind was made up above, and it has one.
        said.0.remove("kind");
        if said.is_empty() {
            return Ok(());
        }
        self.save_cable(of, &said)
    }

    pub(super) fn far_end(&self, of: &Ref, near: &End) -> Option<End> {
        let cable = self.view().cable(of)?;
        let (n, letter, _) = cable.ends().find(|(_, _, end)| *end == near)?;
        cable.across(n, letter).cloned()
    }

    fn move_far_end(&mut self, of: &Ref, near: &End, to: Option<End>) -> Result<(), Stop> {
        let mut cable = self.a_cable(of)?;
        for line in &mut cable.lines {
            if line.a.as_ref() == Some(near) {
                line.b.clone_from(&to);
            } else if line.b.as_ref() == Some(near) {
                line.a.clone_from(&to);
            }
        }
        self.write(of, Body::Cable(cable));
        Ok(())
    }

    fn replace_end(&mut self, of: &Ref, end: &End, with: Option<End>) -> Result<(), Stop> {
        let mut cable = self.a_cable(of)?;
        for line in &mut cable.lines {
            for own in [&mut line.a, &mut line.b] {
                if own.as_ref() == Some(end) {
                    own.clone_from(&with);
                }
            }
        }
        self.write(of, Body::Cable(cable));
        Ok(())
    }

    /// A cable that connects just these two already, or says less of the same:
    /// "SW-B2 7 to ATTIC-B", where now the port of ATTIC-B is known, too.
    fn already(&self, a: &End, b: &End) -> Option<(Ref, u32)> {
        let records = self.draft.records();
        let candidates: Vec<&Ref> = match (a.port(), b.port()) {
            (Some(port), _) | (None, Some(port)) => records.in_socket(port).iter().collect(),
            _ => Vec::new(),
        };
        let of_things = |end: &End| {
            end.gear()
                .map(|gear| records.cables(&gear).to_vec())
                .unwrap_or_default()
        };
        // Between two things of which no port is known there is one cable, and
        // whoever pastes the list twice does not make two of it.
        let loose: Vec<Ref> = of_things(a).into_iter().chain(of_things(b)).collect();
        let agrees = |said: &End, written: &End| {
            said == written
                || match (said, written) {
                    (End::Port { port }, End::Gear { gear }) => {
                        port.gear_of_port().as_ref() == Some(gear)
                    }
                    (End::Gear { gear }, End::Port { port }) => {
                        port.gear_of_port().as_ref() == Some(gear)
                    }
                    _ => false,
                }
        };
        let exact = |said: &End, written: &End| said.port().is_some() && said == written;
        candidates.into_iter().chain(&loose).find_map(|of| {
            let cable = records.row(of)?.cable()?;
            cable.lines.iter().find_map(|line| {
                let (one, other) = (line.a.as_ref()?, line.b.as_ref()?);
                [(one, other), (other, one)]
                    .into_iter()
                    .any(|(x, y)| {
                        agrees(a, x)
                            && agrees(b, y)
                            // Something must hold them together: one socket
                            // that is the same, or two things of which no
                            // port was known, be it then or now.
                            && (exact(a, x)
                                || exact(b, y)
                                || (a.port().is_none() && b.port().is_none())
                                || (x.port().is_none() && y.port().is_none()))
                    })
                    .then(|| (of.clone(), line.n))
            })
        })
    }

    /// It is written already. What is said now may say more of it.
    fn say_more(&mut self, of: &Ref, n: u32, a: &End, b: &End, set: &Set) -> Result<Ref, Stop> {
        let mut cable = self.a_cable(of)?;
        if let Some(line) = cable.lines.iter_mut().find(|line| line.n == n) {
            for said in [a, b] {
                let Some(port) = said.port() else { continue };
                for own in [&mut line.a, &mut line.b].into_iter().flatten() {
                    if matches!(own, End::Gear { gear } if port.gear_of_port().as_ref() == Some(gear))
                    {
                        *own = said.clone();
                        break;
                    }
                }
            }
        }
        self.write(of, Body::Cable(cable));
        self.describe(of, set)?;
        Ok(of.clone())
    }

    fn new_cable(&mut self, mut cable: Cable, set: &Set) -> Result<Ref, Stop> {
        let of = Ref::new(RefKind::Cable, &new_id());
        self.tidy_cable(None, &mut cable, set)?;
        self.write(&of, Body::Cable(cable));
        Ok(of)
    }

    /// A trunk or a breakout: one cable, and a line for each pair.
    fn one_with_many(&mut self, pairs: &[(End, End)], set: &Set) -> Result<Ref, Stop> {
        let lines: Vec<Line> = pairs
            .iter()
            .zip(1..)
            .map(|((a, b), n)| Line {
                n,
                a: Some(a.clone()),
                b: Some(b.clone()),
                state: None,
            })
            .collect();
        let same = pairs
            .iter()
            .flat_map(|(a, b)| [a, b])
            .filter_map(End::port)
            .flat_map(|port| self.draft.records().in_socket(port))
            .find(|of| {
                self.view().cable(of).is_some_and(|cable| {
                    cable.lines.len() == lines.len()
                        && lines.iter().all(|line| {
                            cable
                                .lines
                                .iter()
                                .any(|own| own.a == line.a && own.b == line.b)
                        })
                })
            })
            .cloned();
        if let Some(of) = same {
            self.describe(&of, set)?;
            return Ok(of);
        }
        let mut cable = self.onto(set, &Cable::default())?;
        cable.lines = lines;
        self.new_cable(cable, set)
    }

    /// What a cable is called where it has a number, else what it connects.
    pub(super) fn what_it_is(&self, of: &Ref) -> String {
        let view = self.view();
        match view.cable(of) {
            Some(cable) if cable.number.is_none() && cable.rec.name.is_empty() => {
                format!("the one from {}", view.between(cable))
            }
            _ => view.name(of),
        }
    }

    /// Marks on the ports, cages without a module, the wrong glass, a supply
    /// of another voltage. All but the last passes.
    fn worth_saying(&mut self, pairs: &[(End, End)], cable: &Cable) {
        let mut said = Vec::new();
        let mut things: Vec<Ref> = Vec::new();
        let look = cable.look.as_ref();
        for (a, b) in pairs {
            let view = self.view();
            for end in [a, b] {
                if let Some(port) = end.port()
                    && let Some(written) = view.records.row(port).and_then(|row| row.port())
                {
                    said.extend(port_marks(&view.name(port), written));
                }
                if let Some(gear) = end.gear()
                    && !things.contains(&gear)
                {
                    if let Some(keep_off) =
                        view.gear(&gear).and_then(|gear| gear.rec.keep_off.as_ref())
                    {
                        said.push(touched(&view.name(&gear), keep_off));
                    }
                    things.push(gear);
                }
            }
            let sockets: Vec<(String, Socket)> = [a, b]
                .into_iter()
                .filter_map(|end| Some((view.end(end), self.socket(end.port()?)?)))
                .collect();
            let sockets: Vec<(&str, Socket)> = sockets
                .iter()
                .map(|(name, socket)| (name.as_str(), *socket))
                .collect();
            let meets: Vec<(String, String)> = [a, b]
                .into_iter()
                .filter_map(|end| end.port()?.other_side())
                .flat_map(|port| view.records.in_socket(&port).to_vec())
                .filter_map(|of| {
                    let glass = view.cable(&of)?.look.as_ref()?.of_type.clone()?;
                    Some((self.what_it_is(&of), glass))
                })
                .collect();
            let meets: Vec<(&str, &str)> = meets
                .iter()
                .map(|(name, glass)| (name.as_str(), glass.as_str()))
                .collect();
            said.extend(cord(CordFacts {
                kind: cable.kind,
                cable_type: look.and_then(|look| look.of_type.as_deref()),
                length_mm: look.and_then(|look| look.length_mm),
                sockets: &sockets,
                meets: &meets,
            }));
            said.extend(self.volts(a, b));
        }
        // Twenty-four cords into one reserved panel say it once each, and
        // nobody reads more than a few.
        said.dedup();
        said.truncate(12);
        self.said.extend(said);
    }

    fn socket(&self, port: &Ref) -> Option<Socket> {
        let parts = port.port_parts()?;
        let gear = self.view().gear(&Ref::gear(parts.gear))?;
        let at: u32 = parts.key.parse().ok()?;
        Sockets::parse(gear.ports.as_deref()?)?.at(at)
    }

    /// An injector or a supply gives what it gives, whatever is behind it.
    fn volts(&self, a: &End, b: &End) -> Option<nocturne_cabling::rules::Problem> {
        let view = self.view();
        let (a, b) = (a.gear()?, b.gear()?);
        let volts = |of: &Ref| view.gear(of).and_then(|gear| gear.volts);
        let gives = |of: &Ref| view.kind(of).does().carries_power;
        let (supply, device) = match (gives(&a), gives(&b)) {
            (true, false) => (a, b),
            (false, true) => (b, a),
            _ => return None,
        };
        voltage(
            &view.name(&supply),
            volts(&supply)?,
            &view.name(&device),
            volts(&device)?,
        )
    }
}

/// Which end of the one side goes with which of the other.
fn pair_up(a: Vec<End>, b: Vec<End>, op: &Connect) -> Result<Vec<(End, End)>, Stop> {
    let count = a.len().max(b.len());
    // A thing without a port, and a text, stand for as many as are needed.
    let spread = |ends: Vec<End>| match ends.as_slice() {
        [one] if one.port().is_none() => vec![one.clone(); count],
        _ => ends,
    };
    let (a, b) = (spread(a), spread(b));
    if a.len() != b.len() {
        return Err(stop(
            Code::CountsDiffer,
            format!(
                "{} on one side and {} on the other.",
                counted(a.len(), "port"),
                b.len()
            ),
        ));
    }
    Ok(op
        .order
        .of_a(count)
        .into_iter()
        .zip(b)
        .map(|(of_a, b)| (a[of_a].clone(), b))
        .collect())
}

/// `00[101-124]` for twenty-four cables is a number each.
fn numbers_for(set: &Set, count: usize) -> Result<Option<Vec<String>>, Stop> {
    let Some(number) = set.text("number") else {
        return Ok(None);
    };
    let numbers = range::names(number).map_err(|err| stop(Code::Range, format!("{err}.")))?;
    if numbers.len() != count {
        return Err(stop(
            Code::CountsDiffer,
            format!(
                "“{number}” is {} for {}.",
                counted(numbers.len(), "number"),
                counted(count, "cable")
            ),
        ));
    }
    Ok(Some(numbers))
}
