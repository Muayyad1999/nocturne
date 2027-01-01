//! What is written on ports.

use std::collections::HashSet;

use nocturne_cabling::ident::{Names, PortName, Ports, PortsOf, Ref};
use nocturne_cabling::model::{Body, Port, Src};
use nocturne_cabling::op::{self, WritePorts};
use nocturne_cabling::range;
use nocturne_cabling::rules::Code;

use super::names::{From, side_word};
use super::{Doing, Stop, counted, stop};

impl Doing<'_> {
    pub(super) fn port_write(&mut self, op: &WritePorts) -> Result<Vec<Ref>, Stop> {
        let (mut all, mut seen) = (Vec::new(), HashSet::new());
        for of in self.things_and_ports(&op.ports, &From::default())? {
            if of.ports.is_empty() {
                return Err(stop(
                    Code::NoSuchPort,
                    format!("Say which port of {}.", self.name(&of.gear.of)),
                ));
            }
            all.extend(of.refs().filter(|port| seen.insert(port.clone())));
        }
        let set = self.fields::<Port>(&op.set, &From::default())?;
        for of in &all {
            self.unchanged(of, op.rev)?;
            let before = self
                .draft
                .records()
                .row(of)
                .and_then(|row| row.port().cloned())
                .unwrap_or_default();
            let port = self.onto(&set, &before)?;
            if port.vlan.is_some_and(|vlan| !(1..=4094).contains(&vlan)) {
                return Err(stop(Code::WrongValue, "A VLAN is a number from 1 to 4094."));
            }
            self.own_fields(&port.fields, &set)?;
            // A row for a port of which nothing is written is not a record.
            let mut bare = port.clone();
            bare.src = Src::default();
            if bare.is_blank() {
                self.draft.remove(of);
            } else {
                self.write(of, Body::Port(port));
            }
        }
        self.secrets_in(&set);
        Ok(all)
    }

    /// Ports, or things whose port nobody said, in the order they were named.
    pub(super) fn things_and_ports(
        &mut self,
        side: &op::Side,
        from: &From,
    ) -> Result<Vec<PortsOf>, Stop> {
        let said = match side {
            op::Side::Said(said) => std::slice::from_ref(said),
            op::Side::Many(many) => many.as_slice(),
            op::Side::Text(_) => &[],
        };
        let (mut all, mut count) = (Vec::new(), 0);
        for said in said {
            let of = self.ports_of(said, from)?;
            // One range has its limit, and a list of them has the same.
            count += of.iter().map(|of| of.ports.len().max(1)).sum::<usize>();
            if count > range::MOST {
                return Err(stop(
                    Code::Range,
                    format!(
                        "That would be {count}; {} is the most at once.",
                        range::MOST
                    ),
                ));
            }
            all.extend(of);
        }
        if all.is_empty() {
            return Err(stop(Code::Range, "No port is named."));
        }
        let mut not_read: Vec<Ref> = Vec::new();
        for of in &all {
            if let Some(port) = of.ports.iter().find(|port| port.is_virtual) {
                return Err(stop(
                    Code::NoSocket,
                    format!(
                        "{} of {} is not a socket: nothing can be plugged into it.",
                        port.shown,
                        self.name(&of.gear.of)
                    ),
                ));
            }
            let is_known = !matches!(self.view().ports(&of.gear.of), Ports::NotKnown { .. });
            if !of.ports.is_empty() && !is_known && !not_read.contains(&of.gear.of) {
                not_read.push(of.gear.of.clone());
                let ports: &[PortName] = &of.ports;
                let has = match ports {
                    [one] => format!("a port {}{}", one.shown, side_word(of.side)),
                    _ => format!("these {}", counted(ports.len(), "port")),
                };
                let name = self.name(&of.gear.of);
                let why = if self.view().device(&of.gear.of).is_some() {
                    "was never read"
                } else {
                    "has no list of its ports yet"
                };
                self.say(
                    Code::PortNotRead,
                    format!("{name} {why}, so nobody can say whether it has {has}."),
                );
            }
        }
        Ok(all)
    }
}
