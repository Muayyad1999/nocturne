//! A handful of rows with the names they have, for trying a text or a rule
//! without a database.

use std::collections::HashMap;
use std::sync::Arc;

use crate::ident::{
    By, Form, Known, Names, Nearest, PortName, Ports, Ref, RefKind, Sockets, fold, port_number,
};
use crate::model::{Alias, Body, Gear, GearKind, GearState, Place, PlaceKind, Row};
use crate::read::{Device, Records};

/// A few places and things, looked through from end to end at every question.
#[derive(Clone, Debug, Default)]
pub struct Handful {
    pub rows: Vec<Row>,
    /// The ports read from a device, by the id of its thing.
    pub read: HashMap<String, Vec<String>>,
    /// What the inventory says of a thing, by the thing's id.
    pub devices: HashMap<String, Device>,
}

impl Handful {
    pub fn new() -> Handful {
        Handful::default()
    }

    /// Any record.
    pub fn add(&mut self, of: Ref, body: Body) {
        self.rows.push(Row { of, rev: 1, body });
    }

    pub fn place(&mut self, id: &str, name: &str, parent: Option<&str>) {
        let mut place = Place {
            kind: crate::ident::guess_kind(name, None),
            parent: parent.map(Ref::place),
            ..Place::default()
        };
        place.rec.name = name.to_owned();
        self.add(Ref::place(id), Body::Place(place));
    }

    pub fn lab_place(&mut self, id: &str, name: &str, lab: &str) {
        let mut place = Place {
            kind: PlaceKind::Closet,
            ..Place::default()
        };
        place.rec.name = name.to_owned();
        place.rec.lab_id = Some(lab.to_owned());
        self.add(Ref::place(id), Body::Place(place));
    }

    /// A thing with ports 1 to n (`8p+2c`).
    pub fn box_of(&mut self, id: &str, name: &str, ports: &str, place: Option<&str>) {
        let mut gear = Gear {
            ports: Some(ports.to_owned()),
            place: place.map(Ref::place),
            ..Gear::default()
        };
        gear.rec.name = name.to_owned();
        self.add(Ref::gear(id), Body::Gear(gear));
    }

    /// A device of the inventory, with the ports that were read from it.
    pub fn in_inventory(
        &mut self,
        id: &str,
        device: Device,
        ports: &[String],
        place: Option<&str>,
    ) {
        let mut gear = Gear {
            kind: GearKind::Switch,
            place: place.map(Ref::place),
            device_id: Some(id.to_owned()),
            ..Gear::default()
        };
        gear.rec.name.clone_from(&device.name);
        self.add(Ref::gear(id), Body::Gear(gear));
        self.read.insert(id.to_owned(), ports.to_vec());
        self.devices.insert(id.to_owned(), device);
    }

    /// It is out of service, and had this name.
    pub fn retire(&mut self, id: &str, name: &str) {
        if let Some(Body::Gear(gear)) = self.body(&Ref::gear(id)) {
            gear.state = GearState::Retired;
            gear.rec.name = name.to_owned();
        }
    }

    pub fn old_name(&mut self, id: &str, name: &str, until: i64) {
        if let Some(rec) = self.body(&Ref::gear(id)).and_then(Body::rec_mut) {
            rec.aliases.push(Alias {
                name: name.to_owned(),
                until: Some(until),
            });
        }
    }

    fn body(&mut self, of: &Ref) -> Option<&mut Body> {
        self.rows
            .iter_mut()
            .find(|row| row.of == *of)
            .map(|row| &mut row.body)
    }

    fn known(&self) -> impl Iterator<Item = Known> {
        self.rows.iter().flat_map(|row| {
            let state = row.gear().map_or(GearState::InPlace, |gear| gear.state);
            let rec = row.body.rec();
            let one = move |by: By, text: &str, until: Option<i64>| Known {
                of: row.of.clone(),
                by,
                text: text.to_owned(),
                until,
                state,
                closed: row.place().is_some_and(|place| place.closed.is_some()),
            };
            let mut all = Vec::new();
            if let Some(rec) = rec {
                all.push(one(By::Name, &rec.name, None));
                all.extend(rec.code.iter().map(|code| one(By::Code, code, None)));
                all.extend(rec.aliases.iter().map(|alias| {
                    let by = if alias.until.is_some() {
                        By::Old
                    } else {
                        By::Alias
                    };
                    one(by, &alias.name, alias.until)
                }));
            }
            if let Some(place) = row.place() {
                all.extend(place.short.iter().map(|short| one(By::Short, short, None)));
                all.extend(
                    place
                        .number
                        .iter()
                        .map(|number| one(By::Number, number, None)),
                );
            }
            if let Some(gear) = row.gear() {
                if let Some(device) = self.devices.get(row.of.id()) {
                    all.extend(
                        device
                            .address
                            .iter()
                            .map(|address| one(By::Address, address, None)),
                    );
                    all.extend(
                        device
                            .serial
                            .iter()
                            .map(|serial| one(By::Serial, serial, None)),
                    );
                }
                all.extend(gear.macs.iter().map(|mac| one(By::Mac, mac, None)));
                all.extend(
                    gear.serial
                        .iter()
                        .map(|serial| one(By::Serial, serial, None)),
                );
                all.extend(gear.asset.iter().map(|asset| one(By::Asset, asset, None)));
            }
            if let Some(cable) = row.cable() {
                all.extend(
                    cable
                        .number
                        .iter()
                        .map(|number| one(By::Number, number, None)),
                );
            }
            all
        })
    }
}

impl Names for Handful {
    fn called(&self, key: &str) -> Vec<Known> {
        self.known()
            .filter(|known| fold(&known.text).keys().any(|other| other == key))
            .collect()
    }

    fn canonical(&self, of: &Ref) -> Option<Ref> {
        match of.gear_of_port() {
            Some(gear) => self.canonical(&gear).map(|_| of.clone()),
            None => self
                .rows
                .iter()
                .any(|row| row.of == *of)
                .then(|| of.clone()),
        }
    }

    fn row(&self, of: &Ref) -> Option<Arc<Row>> {
        self.rows
            .iter()
            .find(|row| row.of == *of)
            .cloned()
            .map(Arc::new)
    }

    fn name(&self, of: &Ref) -> String {
        match of.port_parts() {
            Some(port) => format!("{} {}", self.name(&Ref::gear(port.gear)), port.key),
            None => self
                .row(of)
                .and_then(|row| row.body.rec().map(|rec| rec.name.clone()))
                .unwrap_or_else(|| of.to_string()),
        }
    }

    fn inside(&self, of: &Ref) -> Option<Ref> {
        let row = self.row(of)?;
        match &row.body {
            Body::Place(place) => place.parent.clone(),
            Body::Gear(gear) => gear.place.clone(),
            _ => None,
        }
    }

    fn lab(&self, of: &Ref) -> Option<String> {
        std::iter::once(of.clone())
            .chain(self.above(of))
            .find_map(|of| self.row(&of)?.body.rec()?.lab_id.clone())
    }

    fn ports(&self, gear: &Ref) -> Ports {
        let named = |name: &str| PortName {
            key: name.to_owned(),
            shown: name.to_owned(),
            printed: None,
            number: port_number(name),
            is_virtual: crate::ident::is_virtual(name),
        };
        if let Some(read) = self.read.get(gear.id()) {
            return Ports::Listed(read.iter().map(|name| named(name)).collect());
        }
        let count = self
            .row(gear)
            .and_then(|row| Sockets::parse(row.gear()?.ports.as_deref()?));
        match count {
            Some(count) => {
                Ports::Listed((1..=count.total()).map(|n| named(&n.to_string())).collect())
            }
            None => Ports::NotKnown { long: false },
        }
    }

    fn nearest(&self, text: &str, kinds: &[RefKind]) -> Vec<Known> {
        let mut nearest = Nearest::to(Form::of(text));
        for known in self
            .known()
            .filter(|known| kinds.contains(&known.of.kind()))
        {
            nearest.offer(&Form::of(&known.text), || known.clone());
        }
        nearest.found()
    }
}

impl Records for Handful {
    fn all(&self, kind: RefKind) -> Vec<Ref> {
        self.rows
            .iter()
            .filter(|row| row.of.is(kind))
            .map(|row| row.of.clone())
            .collect()
    }

    fn cables(&self, gear: &Ref) -> Vec<Ref> {
        self.rows
            .iter()
            .filter(|row| {
                row.cable().is_some_and(|cable| {
                    cable
                        .ends()
                        .any(|(_, _, end)| end.gear().as_ref() == Some(gear))
                })
            })
            .map(|row| row.of.clone())
            .collect()
    }

    fn in_socket(&self, port: &Ref) -> Vec<Ref> {
        self.rows
            .iter()
            .filter(|row| {
                row.cable()
                    .is_some_and(|cable| cable.ends().any(|(_, _, end)| end.port() == Some(port)))
            })
            .map(|row| row.of.clone())
            .collect()
    }

    fn device(&self, gear: &Ref) -> Option<Device> {
        self.devices.get(gear.id()).cloned()
    }

    fn kind(&self, gear: &Ref) -> GearKind {
        self.row(gear)
            .and_then(|row| row.gear().map(|gear| gear.kind))
            .unwrap_or_default()
    }

    fn line(&self, of: &Ref) -> Option<String> {
        self.inside(of).map(|inside| self.name(&inside))
    }
}
