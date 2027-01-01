//! The VLANs of a copied switch.
//!
//! A switch keeps its VLANs in `vlan.dat`, beside its configuration and not in
//! it (unless it is VTP transparent). A copy made of the configuration alone
//! takes every line of it and has ports in VLANs that do not exist, VLAN
//! interfaces that are down and no routes: a rehearsal on it proves the wrong
//! thing. So the VLANs that were read from the device go into the copy's own
//! `vlan.dat`, and whatever did not get there is said in words.

use nocturne_drivers::model::Vlan;
use nocturne_netsim::VlanRow;

use crate::words;

/// VLANs every switch has of itself: 1, and the four that Token Ring and FDDI
/// left behind. They cannot be made, named or removed.
pub fn built_in(id: u64) -> bool {
    id == 1 || (1002..=1005).contains(&id)
}

/// The VLANs somebody made on the switch, by number.
pub fn made(vlans: &[Vlan]) -> impl Iterator<Item = (u16, &Vlan)> {
    vlans.iter().filter_map(|vlan| {
        let id = vlan.id.filter(|id| !built_in(*id) && *id <= 4094)?;
        Some((u16::try_from(id).ok()?, vlan))
    })
}

/// Whether a switch has stopped carrying this VLAN.
pub fn suspended(status: &str) -> bool {
    status.trim().to_ascii_lowercase().starts_with("sus")
}

/// The name a VLAN has until somebody gives it one.
fn default_name(id: u16) -> String {
    format!("VLAN{id:04}")
}

/// These VLANs as the text of a simulated switch's `vlan.dat`; `None` when
/// there is nothing to put into it.
///
/// A name of several words cannot be written there (nor typed on most
/// switches), so that VLAN goes in without it and [`missing`] says so.
pub fn database(vlans: &[Vlan]) -> Option<String> {
    let mut text = String::new();
    for (id, vlan) in made(vlans) {
        text.push_str(&format!("vlan {id}\n"));
        let name = vlan.name.trim();
        if !name.is_empty() && !name.contains(char::is_whitespace) && name != default_name(id) {
            text.push_str(&format!(" name {name}\n"));
        }
        if suspended(&vlan.status) {
            text.push_str(" state suspend\n");
        }
    }
    (!text.is_empty()).then_some(text)
}

/// What a copy does not have of the VLANs its device was read to have, each
/// in words that can stand alone or after "but".
pub fn missing(device: &[Vlan], copy: &[VlanRow]) -> Vec<String> {
    let (mut absent, mut unnamed) = (Vec::new(), Vec::new());
    let mut said = Vec::new();
    for (id, vlan) in made(device) {
        let Some(row) = copy.iter().find(|row| row.id == id) else {
            absent.push(id);
            continue;
        };
        let name = vlan.name.trim();
        if !name.is_empty() && row.name != name {
            if row.name == default_name(id) {
                unnamed.push(id);
            } else {
                said.push(format!("VLAN {id} is called `{}`, not `{name}`", row.name));
            }
        }
        match (suspended(&vlan.status), suspended(&row.status)) {
            (true, false) => said.push(format!("VLAN {id} is active, not suspended")),
            (false, true) => said.push(format!("VLAN {id} is suspended, not active")),
            _ => {}
        }
    }
    let mut missing = Vec::new();
    match absent.as_slice() {
        [] => {}
        [id] => missing.push(format!("VLAN {id} is missing")),
        ids => missing.push(format!("VLANs {} are missing", words::list(ids))),
    }
    match unnamed.as_slice() {
        [] => {}
        [id] => missing.push(format!("VLAN {id} without its name")),
        ids => missing.push(format!("VLANs {} without their names", words::list(ids))),
    }
    missing.extend(said);
    let unread = device
        .iter()
        .filter(|vlan| vlan.id.is_none_or(|id| id == 0 || id > 4094))
        .count();
    if unread > 0 {
        missing.push(format!(
            "{} whose number could not be read",
            words::count(unread, "VLAN", "VLANs")
        ));
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vlan(id: u64, name: &str, status: &str) -> Vlan {
        Vlan {
            id: Some(id),
            name: name.into(),
            status: status.into(),
            interfaces: Vec::new(),
        }
    }

    fn row(id: u16, name: &str, status: &str) -> VlanRow {
        VlanRow {
            id,
            name: name.into(),
            status: status.into(),
            ports: Vec::new(),
        }
    }

    #[test]
    fn a_database_holds_what_somebody_made_and_nothing_a_switch_has_of_itself() {
        let vlans = [
            vlan(1, "default", "active"),
            vlan(10, "Staff", "active"),
            vlan(20, "VLAN0020", "act/lshut"),
            vlan(30, "Old", "suspended"),
            vlan(998, "Two words", "active"),
            vlan(1002, "fddi-default", "act/unsup"),
        ];
        assert_eq!(
            database(&vlans).as_deref(),
            Some("vlan 10\n name Staff\nvlan 20\nvlan 30\n name Old\n state suspend\nvlan 998\n")
        );
        assert_eq!(
            database(&vlans[..1]),
            None,
            "a switch with no VLANs needs none"
        );
        let read = nocturne_netsim::Lab::from_spec(&nocturne_netsim::LabSpec {
            nodes: vec![nocturne_netsim::NodeSpec {
                name: "SW".into(),
                model: "switch".into(),
                vlan_dat: database(&vlans),
                ..Default::default()
            }],
            ..Default::default()
        });
        assert!(read.is_ok(), "the simulator takes it");
    }

    #[test]
    fn what_a_copy_lacks_is_named_and_what_it_has_is_not() {
        let device = [
            vlan(1, "default", "active"),
            vlan(10, "Staff", "active"),
            vlan(20, "Guests", "active"),
            vlan(30, "Voice", "active"),
            vlan(40, "Printers", "suspended"),
            vlan(998, "Two words", "active"),
            vlan(1005, "trnet-default", "act/unsup"),
        ];
        let whole: Vec<VlanRow> = vec![
            row(10, "Staff", "active"),
            row(20, "Guests", "active"),
            row(30, "Voice", "active"),
            row(40, "Printers", "suspended"),
            row(998, "Two words", "active"),
        ];
        assert_eq!(missing(&device, &whole), Vec::<String>::new());

        let partly = vec![
            row(10, "Staff", "active"),
            row(20, "Visitors", "active"),
            row(40, "Printers", "active"),
            row(998, "VLAN0998", "active"),
        ];
        assert_eq!(
            missing(&device, &partly),
            [
                "VLAN 30 is missing",
                "VLAN 998 without its name",
                "VLAN 20 is called `Visitors`, not `Guests`",
                "VLAN 40 is active, not suspended",
            ]
        );
        assert_eq!(
            missing(&device, &[]),
            ["VLANs 10, 20, 30, 40 and 998 are missing"]
        );
        assert_eq!(
            missing(
                &[
                    Vlan::default(),
                    vlan(998, "A b", "active"),
                    vlan(999, "C d", "active")
                ],
                &[
                    row(998, "VLAN0998", "active"),
                    row(999, "VLAN0999", "active")
                ]
            ),
            [
                "VLANs 998 and 999 without their names",
                "1 VLAN whose number could not be read"
            ]
        );
    }
}
