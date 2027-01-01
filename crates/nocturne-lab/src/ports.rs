//! What a cable can be put into at a node: the simulator's own answer, so that
//! no screen has to guess it from the names of a node's interfaces. A VLAN
//! interface, a loopback and a port channel are interfaces and no ports.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use nocturne_netsim::{
    CableKind, CliKind, Lab, LabSnapshot, NodeId, NodeView, catalog, radio_catalog,
};

use crate::model::NodePorts;

/// How the simulator names the radio of a radio bridge. A wire does not go
/// into it, and nothing else takes a radio link.
const RADIO_PORT: &str = "Dot11Radio";

/// Model → the ports of it that take a wire.
fn wired() -> &'static HashMap<String, Vec<String>> {
    static WIRED: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    WIRED.get_or_init(|| {
        let radios = radio_catalog().into_iter().map(|mut info| {
            info.interfaces.retain(|port| !port.starts_with(RADIO_PORT));
            info
        });
        catalog()
            .into_iter()
            .chain(radios)
            .map(|info| (info.id, info.interfaces))
            .collect()
    })
}

/// The ports of a model that take a wire, in the order of its front.
pub fn of_model(model: &str) -> &'static [String] {
    wired().get(model).map(Vec::as_slice).unwrap_or_default()
}

/// The ports of a node a cable of this kind can still be put into.
pub fn free(sim: &Lab, node: &NodeView, cable: CableKind) -> Vec<String> {
    let wires = of_model(&node.model);
    let radio = matches!(cable, CableKind::Radio { .. });
    sim.free_interfaces(node.id)
        .into_iter()
        .filter(|port| wires.contains(port) != radio)
        .collect()
}

/// The console port of a node, whether or not a cable is in it.
pub fn console(node: &NodeView) -> Option<&'static str> {
    match node.cli {
        CliKind::Ios => Some("Console"),
        CliKind::Host => Some("RS232"),
        CliKind::None => None,
    }
}

/// Every node of the lab with what a cable can be put into there.
pub fn of_lab(sim: &Lab, snapshot: &LabSnapshot) -> BTreeMap<String, NodePorts> {
    let on_a_console: Vec<NodeId> = snapshot
        .links
        .iter()
        .filter(|link| link.cable == CableKind::Console)
        .flat_map(|link| [link.a, link.b])
        .collect();
    snapshot
        .nodes
        .iter()
        .map(|node| {
            let ports = NodePorts {
                free: free(sim, node, CableKind::Auto),
                total: of_model(&node.model).len(),
                console: console(node)
                    .filter(|_| !on_a_console.contains(&node.id))
                    .map(str::to_string),
            };
            (node.name.clone(), ports)
        })
        .collect()
}
