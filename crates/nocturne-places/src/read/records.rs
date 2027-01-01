//! The picture as the engine wants it: everything a list can name.

use std::sync::Arc;

use nocturne_cabling::ident::{By, Known, Names, Ports, Ref, RefKind};
use nocturne_cabling::model::{GearKind, GearState, Row};
use nocturne_cabling::read::{Device, Records};

use crate::picture::View;

/// The records, as a list of real things or one of a lab may see them.
pub struct Now<'a> {
    pub view: View<'a>,
    /// The lab the list is for.
    pub lab: Option<String>,
}

impl Names for Now<'_> {
    fn called(&self, key: &str) -> Vec<Known> {
        self.view.called(key)
    }

    fn canonical(&self, of: &Ref) -> Option<Ref> {
        self.view.canonical(of)
    }

    fn row(&self, of: &Ref) -> Option<Arc<Row>> {
        self.view.row(of)
    }

    fn name(&self, of: &Ref) -> String {
        self.view.name(of)
    }

    fn inside(&self, of: &Ref) -> Option<Ref> {
        self.view.inside(of)
    }

    fn lab(&self, of: &Ref) -> Option<String> {
        self.view.lab(of)
    }

    fn ports(&self, gear: &Ref) -> Ports {
        self.view.ports(gear)
    }

    fn nearest(&self, text: &str, kinds: &[RefKind]) -> Vec<Known> {
        self.view.nearest(text, kinds)
    }

    fn above(&self, of: &Ref) -> Vec<Ref> {
        self.view.above(of)
    }
}

impl Records for Now<'_> {
    fn all(&self, kind: RefKind) -> Vec<Ref> {
        let all: Vec<Ref> = match kind {
            RefKind::Gear => self.view.things().collect(),
            RefKind::Contact => self.view.records.contacts().cloned().collect(),
            _ => self
                .view
                .records
                .rows()
                .filter(|row| row.of.is(kind))
                .map(|row| row.of.clone())
                .collect(),
        };
        all.into_iter()
            .filter(|of| self.view.lab(of) == self.lab)
            .collect()
    }

    fn cables(&self, gear: &Ref) -> Vec<Ref> {
        self.view.records.cables(gear).to_vec()
    }

    fn in_socket(&self, port: &Ref) -> Vec<Ref> {
        self.view.records.in_socket(port).to_vec()
    }

    fn device(&self, gear: &Ref) -> Option<Device> {
        let seen = self.view.device(gear)?;
        Some(Device {
            name: seen.name.clone(),
            address: Some(seen.address.clone()).filter(|address| !address.is_empty()),
            model: seen.model.clone(),
            serial: seen.serial.clone(),
        })
    }

    fn kind(&self, gear: &Ref) -> GearKind {
        self.view.kind(gear)
    }

    fn line(&self, of: &Ref) -> Option<String> {
        let known = Known {
            of: of.clone(),
            by: By::Name,
            text: self.view.name(of),
            until: None,
            state: self
                .view
                .gear(of)
                .map_or(GearState::InPlace, |gear| gear.state),
            closed: self.view.is_closed(of),
        };
        self.view.line(&known)
    }
}
