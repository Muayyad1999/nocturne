//! Things: made, changed, put somewhere, taken out of service, removed.

use nocturne_app::util::new_id;
use nocturne_cabling::ident::{self, Names, Ref, Sockets, same_name};
use nocturne_cabling::model::{At, Body, End, Gear, GearState, MAX_UNITS, PlaceKind};
use nocturne_cabling::op::{Cables, GearOp, Op, PutGear, RemoveGear, RetireGear, SaveGear};
use nocturne_cabling::rules::{Code, Problem};
use serde_json::Value;

use super::fields::said_in;
use super::names::From;
use super::place::goes;
use super::{Doing, Stop, counted, stop};

/// What the end of a cable begins with that nobody plugged in again. The name
/// of a thing comes after it, so `places.forget` looks for it.
pub(crate) const WAS_IN: &str = "loose, was in ";

impl Doing<'_> {
    pub(super) fn gear_save(&mut self, op: &SaveGear) -> Result<Ref, Stop> {
        // Where it goes says on which side it is looked for: the lab's R1 for
        // a place of that lab, else the real one.
        let to = said_in(&op.set, "place")
            .map(|said| self.place(&said, &From::default()))
            .transpose()?;
        let from = From {
            near: None,
            lab: to.as_ref().and_then(|to| self.view().lab(to)),
        };
        let known = match &op.of {
            Some(said) => Some(self.thing(said, &from)?),
            None => None,
        };
        if let Some(of) = &known {
            self.unchanged(of, op.rev)?;
        }
        let near = known.as_ref().map(|of| self.from(of)).unwrap_or(from);
        let mut set = self.fields::<Gear>(&op.set, &near)?;
        let before = known.as_ref().and_then(|of| self.view().gear(of).cloned());
        self.of_the_inventory(known.as_ref(), &mut set)?;
        self.which_device(known.as_ref(), &mut set)?;
        let mut base = before.clone().unwrap_or_default();
        if let Some(at) = set.get("at")
            && serde_json::from_value::<At>(at.clone()).is_ok()
        {
            // A whole new "where exactly", and not a mixture with the old one.
            base.at = None;
        }
        let mut gear = self.onto(&set, &base)?;
        let old = before.clone().unwrap_or_default();
        if gear.device_id.is_some() && gear.device_id != old.device_id {
            self.takes_its_name(&mut gear);
        } else if gear.device_id.is_none() && old.device_id.is_some() && gear.rec.name.is_empty() {
            // It is a thing of its own again, and has no name but that one.
            if let Some(of) = &known {
                gear.rec.name = self.name(of);
            }
        }
        let is_of_the_inventory =
            gear.device_id.is_some() || known.as_ref().is_some_and(|of| of.device_id().is_some());
        if gear.rec.name.is_empty() && !is_of_the_inventory {
            return Err(stop(
                Code::NoName,
                "A thing needs a name. Nobody will find it again without one.",
            ));
        }
        self.tidy(
            before.as_ref().map(|before| &before.rec),
            &mut gear.rec,
            &set,
        )?;
        self.values_fit(&mut gear)?;
        if gear.place != old.place && gear.place.is_some() {
            gear.nowhere = None;
            if set.get("at").is_none() {
                gear.at = None;
            }
        } else if gear.nowhere != old.nowhere && gear.nowhere.is_some() {
            gear.place = None;
            gear.at = None;
        }
        self.where_exactly(&mut gear)?;
        self.in_use_or_spare(&old, &mut gear);
        let of = known.unwrap_or_else(|| Ref::gear(&new_id()));
        self.write_gear(&of, gear);
        Ok(of)
    }

    /// The name, the model and the serial number of a device are the
    /// inventory's, as far as it has them.
    fn of_the_inventory(
        &self,
        of: Option<&Ref>,
        set: &mut nocturne_cabling::op::Set,
    ) -> Result<(), Stop> {
        let Some(device) = of.and_then(|of| self.view().device(of).cloned()) else {
            return Ok(());
        };
        for (field, theirs) in [
            ("name", Some(&device.name)),
            ("model", device.model.as_ref()),
            ("serial", device.serial.as_ref()),
        ] {
            let Some(theirs) = theirs else { continue };
            match set.get(field) {
                None => {}
                Some(Value::Null) => {
                    set.0.remove(field);
                }
                Some(Value::String(text)) if text == theirs => {
                    set.0.remove(field);
                }
                Some(_) => {
                    return Err(stop(
                        Code::Inventory,
                        format!(
                            "The {field} of {} stands in the inventory. Change it on its page there.",
                            device.name
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Which inventory device it is: by its id, or by anything it is found by.
    fn which_device(
        &mut self,
        of: Option<&Ref>,
        set: &mut nocturne_cabling::op::Set,
    ) -> Result<(), Stop> {
        let Some(Value::String(said)) = set.get("device_id").cloned() else {
            return Ok(());
        };
        if of.is_some_and(|of| of.device_id().is_some()) {
            return Err(stop(
                Code::DeviceTaken,
                "This is a device of the inventory itself. Say it of the other one.",
            ));
        }
        let id = match self.view().readings.device(&said) {
            Some(device) => device.id.clone(),
            None => {
                let found = self.thing(&said.as_str().into(), &From::default())?;
                let id = self.view().device_id(&found).map(str::to_owned);
                id.ok_or_else(|| {
                    stop(
                        Code::NotThat,
                        format!("{} is not in the inventory.", self.name(&found)),
                    )
                })?
            }
        };
        let already = Ref::device(&id);
        let is_its_own = of.is_some_and(|of| self.view().thing_of(&id) == *of);
        if !is_its_own && self.draft.records().knows(&already) {
            return Err(stop(
                Code::DeviceTaken,
                format!(
                    "There are records about {} already: its place, its ports or its cables. \
                     Remove one of the two.",
                    self.name(&already)
                ),
            ));
        }
        set.0.insert("device_id".into(), Value::String(id));
        Ok(())
    }

    /// Made by hand and now in the inventory: from here on that is where its
    /// name stands, and the one it had still finds it.
    fn takes_its_name(&self, gear: &mut Gear) {
        let Some(device) = gear
            .device_id
            .as_deref()
            .and_then(|id| self.view().readings.device(id))
        else {
            return;
        };
        if !gear.rec.name.is_empty() && !same_name(&gear.rec.name, &device.name) {
            let name = gear.rec.name.clone();
            gear.rec
                .aliases
                .push(nocturne_cabling::model::Alias { name, until: None });
        }
        gear.rec.name.clear();
        if device.model.is_some() {
            gear.model = None;
        }
        if device.serial.is_some() {
            gear.serial = None;
        }
    }

    fn values_fit(&self, gear: &mut Gear) -> Result<(), Stop> {
        for mac in &mut gear.macs {
            let Some(plain) = ident::mac(mac) else {
                return Err(stop(
                    Code::WrongValue,
                    format!(
                        "“{mac}” is no MAC address. One is written 00:1a:2b:3c:4d:5e, \
                         001a.2b3c.4d5e or 00-1A-2B-3C-4D-5E."
                    ),
                ));
            };
            *mac = plain;
        }
        gear.macs.sort();
        gear.macs.dedup();
        if let Some(ports) = &mut gear.ports {
            let Some(sockets) = Sockets::parse(ports) else {
                return Err(stop(
                    Code::WrongValue,
                    format!(
                        "“{ports}” does not say which ports it has. Eight copper ports with \
                         power and two without are 8p+2c."
                    ),
                ));
            };
            *ports = sockets.to_string();
        }
        let numbers = [
            ("power it gives", gear.budget_w),
            ("power it takes", gear.needs_w),
            ("voltage", gear.volts),
        ];
        for (what, number) in numbers {
            if number.is_some_and(|number| !(0.0..=1_000_000.0).contains(&number)) {
                return Err(stop(
                    Code::WrongValue,
                    format!("The {what} is a number from 0 up."),
                ));
            }
        }
        Ok(())
    }

    /// On another thing it is where that is; in a rack it is in the units
    /// there are.
    fn where_exactly(&mut self, gear: &mut Gear) -> Result<(), Stop> {
        match &gear.at {
            Some(At::On { on, .. }) => {
                let there = self.view().inside(on);
                if gear.place.is_some() && gear.place != there {
                    return Err(stop(
                        Code::WrongValue,
                        format!(
                            "It cannot stand on {} and be somewhere else.",
                            self.name(on)
                        ),
                    ));
                }
                gear.place = there;
            }
            Some(At::Units { u, h, .. }) => {
                let units = gear
                    .place
                    .as_ref()
                    .and_then(|place| self.view().place(place)?.frame.as_ref())
                    .map_or(MAX_UNITS, |frame| frame.units);
                if *h == 0 || u.saturating_add(*h) > units * 2 {
                    return Err(stop(
                        Code::WrongValue,
                        format!("It does not fit: there are {units} units."),
                    ));
                }
            }
            Some(At::Beside { .. } | At::Spot { .. }) | None => {}
        }
        if gear.at.is_some() && gear.place.is_none() {
            return Err(stop(
                Code::WrongValue,
                "Say at which place it is before you say where exactly there.",
            ));
        }
        Ok(())
    }

    /// What is put into a store is a spare, and what is put anywhere else is
    /// in use, also when it had been taken out of service.
    fn in_use_or_spare(&self, old: &Gear, gear: &mut Gear) {
        if gear.place == old.place && gear.nowhere == old.nowhere {
            return;
        }
        let in_a_store = gear.place.as_ref().is_some_and(|place| {
            let view = self.view();
            std::iter::once(place.clone())
                .chain(view.above(place))
                .any(|at| {
                    view.place(&at)
                        .is_some_and(|place| place.kind == PlaceKind::Store)
                })
        });
        if in_a_store {
            gear.state = GearState::Spare;
        } else if gear.place.is_some() || gear.nowhere.is_some() {
            gear.state = GearState::InPlace;
        }
    }

    /// Write what is known of a thing. Where nothing is any more, a device of
    /// the inventory has no row here.
    pub(super) fn write_gear(&mut self, of: &Ref, gear: Gear) {
        let place = gear.place.clone();
        if of.device_id().is_some() && gear.is_blank() {
            self.draft.remove(of);
        } else {
            self.write(of, Body::Gear(gear));
        }
        self.what_is_on_it_goes_along(of, place.as_ref());
    }

    /// Left where it was, a thing would stand on another one in a closet where
    /// that is not, and nobody could write anything about it any more.
    fn what_is_on_it_goes_along(&mut self, of: &Ref, place: Option<&Ref>) {
        for thing in self.draft.records().named_by(of).to_vec() {
            let Some(old) = self.view().gear(&thing).cloned() else {
                continue;
            };
            let is_on_it = matches!(&old.at, Some(At::On { on, .. }) if on == of);
            if !is_on_it || old.place.as_ref() == place {
                continue;
            }
            let mut gear = old.clone();
            gear.place = place.cloned();
            if place.is_none() {
                gear.at = None;
            }
            self.in_use_or_spare(&old, &mut gear);
            self.write_gear(&thing, gear);
        }
    }

    pub(super) fn gear_put(&mut self, op: &PutGear) -> Result<Ref, Stop> {
        let to = op
            .place
            .as_ref()
            .map(|said| self.place(said, &From::default()))
            .transpose()?;
        let from = From {
            near: None,
            lab: to.as_ref().and_then(|to| self.view().lab(to)),
        };
        let of = self.thing(&op.of, &from)?;
        self.unchanged(&of, op.rev)?;
        let old = self.view().gear(&of).cloned().unwrap_or_default();
        let mut gear = old.clone();
        if gear.place != to || op.at.is_some() || op.nowhere.is_some() {
            gear.at = None;
        }
        gear.place = to;
        gear.nowhere = op.nowhere;
        if let Some(at) = &op.at {
            let near = self.from(gear.place.as_ref().unwrap_or(&of));
            let set = nocturne_cabling::op::Set::new().with("at", at.clone());
            let set = self.fields::<Gear>(&set, &near)?;
            gear.at = self.onto(&set, &gear)?.at;
        }
        self.where_exactly(&mut gear)?;
        self.in_use_or_spare(&old, &mut gear);
        if gear.state == GearState::Retired && gear.place.is_some() {
            // Put where it last was: it is there again.
            gear.state = GearState::InPlace;
        }
        self.write_gear(&of, gear);
        Ok(of)
    }

    pub(super) fn gear_retire(&mut self, op: &RetireGear) -> Result<Ref, Stop> {
        let of = self.thing(&op.of, &From::default())?;
        self.unchanged(&of, op.rev)?;
        let cables = self.draft.records().cables(&of).to_vec();
        let name = self.name(&of);
        match op.cables {
            None if !cables.is_empty() => {
                let mut problem = Problem::new(
                    Code::SayCables,
                    format!(
                        "{name} has {}. Are they taken out too?",
                        counted(cables.len(), "cable")
                    ),
                );
                for (label, cables) in [
                    ("Take them out", Cables::TakeOut),
                    ("They stay and hang loose", Cables::Leave),
                ] {
                    problem = problem.offer(
                        label,
                        Op::Gear(GearOp::Retire(RetireGear {
                            of: (&of).into(),
                            rev: op.rev,
                            cables: Some(cables),
                        })),
                    );
                }
                return Err(Box::new(problem));
            }
            Some(Cables::TakeOut) => {
                for cable in &cables {
                    self.unname(cable, None);
                    self.draft.remove(cable);
                }
                if !cables.is_empty() {
                    self.say(
                        Code::AlsoGoes,
                        format!("{} with it.", goes(cables.len(), "cable")),
                    );
                }
            }
            Some(Cables::Leave) => self.hangs_loose(&of, &cables),
            None => {}
        }
        let mut gear = self.view().gear(&of).cloned().unwrap_or_default();
        gear.state = GearState::Retired;
        self.write_gear(&of, gear);
        Ok(of)
    }

    /// The cables stay where they are; what was plugged in here is not any
    /// more, and the end says where it was.
    fn hangs_loose(&mut self, of: &Ref, cables: &[Ref]) {
        let place = self.view().inside(of);
        for at in cables {
            let Some(mut cable) = self.view().cable(at).cloned() else {
                continue;
            };
            for line in &mut cable.lines {
                for end in [&mut line.a, &mut line.b].into_iter().flatten() {
                    if end.gear().as_ref() == Some(of) {
                        *end = End::Text {
                            place: place.clone(),
                            text: format!("{WAS_IN}{}", self.view().end(end)),
                        };
                    }
                }
            }
            self.write(at, Body::Cable(cable));
        }
    }

    pub(super) fn gear_remove(&mut self, op: &RemoveGear) -> Result<Ref, Stop> {
        let of = self.thing(&op.of, &From::default())?;
        self.unchanged(&of, op.rev)?;
        let cables = self.draft.records().cables(&of).len();
        if cables > 0 {
            return Err(Box::new(
                Problem::new(
                    Code::HangsOnIt,
                    format!(
                        "{} on {}. Take it out of service instead, or take them out first.",
                        hang(cables),
                        self.name(&of)
                    ),
                )
                .offer(
                    "Take it out of service with its cables",
                    Op::Gear(GearOp::Retire(RetireGear {
                        of: (&of).into(),
                        rev: op.rev,
                        cables: Some(Cables::TakeOut),
                    })),
                ),
            ));
        }
        let ports = self.draft.records().ports(&of).to_vec();
        if self.view().device_id(&of).is_some() {
            self.say(
                Code::AlsoGoes,
                format!(
                    "Only what is written here about {} goes: the device stays in the inventory.",
                    self.name(&of)
                ),
            );
        }
        if !ports.is_empty() {
            self.say(
                Code::AlsoGoes,
                format!(
                    "What is written on {} goes with it.",
                    counted(ports.len(), "port")
                ),
            );
        }
        self.secrets_go(std::slice::from_ref(&of));
        for port in &ports {
            self.unname(port, None);
            self.draft.remove(port);
        }
        self.unname(&of, None);
        self.draft.remove(&of);
        Ok(of)
    }
}

/// `4 cables hang`, `1 cable hangs`.
pub(super) fn hang(count: usize) -> String {
    format!(
        "{} {}",
        counted(count, "cable"),
        if count == 1 { "hangs" } else { "hang" }
    )
}
