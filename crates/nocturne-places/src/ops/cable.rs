//! A cable that is there: described, plugged in elsewhere, taken out.

use nocturne_cabling::ident::{self, Ref, RefKind, Wanted};
use nocturne_cabling::model::{Body, Cable, CableKind, End, Passes};
use nocturne_cabling::op::{MoveEnd, RemoveCable, Said, SaveCable, Set, Which};
use nocturne_cabling::rules::{Code, touched};

use super::names::From;
use super::{Doing, Stop, capital, counted, stop};

impl Doing<'_> {
    /// A cable by its number, or by a socket it is in.
    pub(super) fn which_cable(&mut self, said: &Said) -> Result<Ref, Stop> {
        let not_called = match self.one_of(said, &[RefKind::Cable], &From::default()) {
            Ok(of) => return Ok(of),
            Err(problem) if problem.code == Code::Several => return Err(problem),
            Err(problem) => problem,
        };
        let port = {
            let view = self.view();
            let kinds = [RefKind::Gear];
            match ident::find_ports(&view, said.as_str(), Wanted::of(&kinds)) {
                Ok(all) => match all.as_slice() {
                    [one] if one.ports.len() == 1 => one.refs().next(),
                    _ => None,
                },
                Err(_) => None,
            }
        };
        let Some(port) = port else {
            return Err(not_called);
        };
        match self.draft.records().in_socket(&port) {
            [one] => Ok(one.clone()),
            _ => Err(stop(
                Code::NotFound,
                format!(
                    "Nothing is written to be plugged into {}.",
                    self.name(&port)
                ),
            )),
        }
    }

    pub(super) fn a_cable(&self, of: &Ref) -> Result<Cable, Stop> {
        self.view()
            .cable(of)
            .cloned()
            .ok_or_else(|| stop(Code::NotFound, "That cable is gone."))
    }

    pub(super) fn cable_save(&mut self, op: &SaveCable) -> Result<Ref, Stop> {
        let of = self.which_cable(&op.of)?;
        self.unchanged(&of, op.rev)?;
        let near = self.from(&of);
        let set = self.fields::<Cable>(&op.set, &near)?;
        self.save_cable(&of, &set)?;
        Ok(of)
    }

    /// Fields that were looked up already, onto a cable.
    pub(super) fn save_cable(&mut self, of: &Ref, set: &Set) -> Result<(), Stop> {
        let before = self.a_cable(of)?;
        let mut cable = self.onto(set, &before)?;
        self.tidy_cable(Some(&before), &mut cable, set)?;
        self.write(of, Body::Cable(cable));
        Ok(())
    }

    pub(super) fn tidy_cable(
        &mut self,
        before: Option<&Cable>,
        cable: &mut Cable,
        set: &Set,
    ) -> Result<(), Stop> {
        if let Some(before) = before
            && let Some(number) = &before.number
            && cable.number.as_ref() != Some(number)
        {
            // The sticker is still on it.
            cable.rec.aliases.push(nocturne_cabling::model::Alias {
                name: number.clone(),
                until: Some(self.moment.at),
            });
        }
        let known = cable.rec.aliases.clone();
        self.tidy(before.map(|before| &before.rec), &mut cable.rec, set)?;
        // What was just added is old, and was sent by nobody.
        for alias in &mut cable.rec.aliases {
            if let Some(own) = known.iter().find(|own| own.name == alias.name) {
                alias.until = own.until.or(alias.until);
            }
        }
        let was = before
            .map(|before| before.tests.as_slice())
            .unwrap_or_default();
        for test in &mut cable.tests {
            if !was.contains(test) {
                test.by = self.moment.who.clone();
            }
        }
        Ok(())
    }

    pub(super) fn move_end(&mut self, op: &MoveEnd) -> Result<Ref, Stop> {
        let of = self.which_cable(&op.of)?;
        self.unchanged(&of, op.rev)?;
        let mut cable = self.a_cable(&of)?;
        let at = match (op.line, cable.lines.len()) {
            (None, 1) => 0,
            (Some(n), _) if cable.lines.iter().any(|line| line.n == n) => {
                cable.lines.iter().position(|line| line.n == n).unwrap_or(0)
            }
            (None, lines) => {
                return Err(stop(
                    Code::NoSuchLine,
                    format!("It has {}: say which.", counted(lines, "line")),
                ));
            }
            (Some(n), lines) => {
                return Err(stop(
                    Code::NoSuchLine,
                    format!("It has no line {n}, but {}.", counted(lines, "line")),
                ));
            }
        };
        let line = &cable.lines[at];
        let (own, other) = match op.end {
            Which::A => (&line.a, &line.b),
            Which::B => (&line.b, &line.a),
        };
        let from = own
            .as_ref()
            .or(other.as_ref())
            .and_then(End::gear)
            .map(|gear| self.from(&gear))
            .unwrap_or_default();
        let to = match self.ends(&op.to, &from)?.as_slice() {
            [one] => one.clone(),
            several => {
                return Err(stop(
                    Code::CountsDiffer,
                    format!("One end goes to one port, not to {}.", several.len()),
                ));
            }
        };
        if to.port().is_some() && other.as_ref() == Some(&to) {
            return Err(stop(
                Code::OneSocket,
                format!("Its other end is in {} already.", self.view().end(&to)),
            ));
        }
        if let Some(keep_off) = &cable.rec.keep_off {
            let said = touched(&capital(&self.name(&of)), keep_off);
            self.said.push(said);
        }
        let line = &mut cable.lines[at];
        match op.end {
            Which::A => line.a = Some(to),
            Which::B => line.b = Some(to),
        }
        self.write(&of, Body::Cable(cable));
        Ok(of)
    }

    pub(super) fn cable_remove(&mut self, op: &RemoveCable) -> Result<Vec<Ref>, Stop> {
        let of = self.which_cable(&op.of)?;
        self.unchanged(&of, op.rev)?;
        let mut gone = vec![of.clone()];
        let mut stays = 0;
        if op.whole_run {
            for other in self.run_of(&of) {
                let is_fixed = self
                    .view()
                    .cable(&other)
                    .is_some_and(|cable| cable.kind == CableKind::Fixed);
                if other == of {
                    continue;
                }
                if is_fixed {
                    stays += 1;
                } else {
                    gone.push(other);
                }
            }
        }
        if stays > 0 {
            self.say(
                Code::AlsoGoes,
                format!(
                    "{} in the wall {}.",
                    counted(stays, "cable"),
                    if stays == 1 { "stays" } else { "stay" }
                ),
            );
        }
        for of in &gone {
            let keep_off = self
                .view()
                .cable(of)
                .and_then(|cable| cable.rec.keep_off.clone());
            if let Some(keep_off) = keep_off {
                let said = touched(&capital(&self.name(of)), &keep_off);
                self.said.push(said);
            }
            self.unname(of, None);
            self.draft.remove(of);
        }
        Ok(gone)
    }

    /// Every cable of the way it is part of, through panels and plates.
    pub(super) fn run_of(&self, of: &Ref) -> Vec<Ref> {
        let view = self.view();
        let mut run = vec![of.clone()];
        let mut at = 0;
        while let Some(cable) = run.get(at).and_then(|of| view.cable(of)) {
            at += 1;
            for port in cable.ends().filter_map(|(_, _, end)| end.port()) {
                let Some(gear) = port.gear_of_port() else {
                    continue;
                };
                if view.kind(&gear).does().passes != Passes::Through {
                    continue;
                }
                let next = view.through(port);
                for other in next.iter().flat_map(|port| view.records.in_socket(port)) {
                    if !run.contains(other) {
                        run.push(other.clone());
                    }
                }
            }
        }
        run
    }
}
