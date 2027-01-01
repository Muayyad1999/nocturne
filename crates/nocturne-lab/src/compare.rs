//! A copy and the device it was made from, side by side: `show vlan brief`,
//! `show ip interface brief` and `show ip route`, as each of the two was last
//! read.
//!
//! How many lines of a configuration a copy accepted does not say whether it
//! works like its device; these three tables do. A row is the same on both
//! sides, or it differs, and where the difference comes from what a lab is (a
//! port with no cable in it, a neighbour nobody copied, a port the simulated
//! model does not have) the row says so: that one is no fault of the copy, and
//! all the others are worth a look before anybody trusts a rehearsal.

use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use nocturne_app::collect::{self, Stored};
use nocturne_app::{App, AppError, AppResult, Router};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Interface, Kind, Route, Vlan};
use nocturne_netsim::NodeView;
use serde::{Deserialize, Serialize};

use crate::model::{self, CopyOf, LabRecord};
use crate::{api, devices, vlans};

/// Rows of one table that are handed out, of a core router's ten thousand
/// routes: those that differ come first, and what is left out is counted, the
/// rows that are the same and the ones that differ each on their own.
const ROWS: usize = 1_000;

/// And how many of them may be rows that differ.
const DIFFERING: usize = 500;

/// The three tables, in the order somebody looks at them.
const TABLES: [(Kind, &str); 3] = [
    (Kind::Vlans, "show vlan brief"),
    (Kind::Interfaces, "show ip interface brief"),
    (Kind::Routes, "show ip route"),
];

#[derive(Clone, Debug, Serialize)]
pub struct Comparison {
    pub lab_id: String,
    pub node: String,
    /// What the copy took when it was made, and what it did not.
    pub of: CopyOf,
    pub device: Side,
    pub copy: Side,
    pub tables: Vec<Table>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Side {
    /// `None` when it is not in the inventory (any more).
    pub device_id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Table {
    pub kind: Kind,
    /// The command that shows it on the device.
    pub command: &'static str,
    /// What the values of a row are, the first one being its key.
    pub columns: Vec<&'static str>,
    /// When it was read from each of the two; `None` when it never was, and
    /// then there are no rows: nothing can be compared with what is unknown.
    pub device_at: Option<i64>,
    pub copy_at: Option<i64>,
    pub rows: Vec<Row>,
    #[serde(flatten)]
    pub counts: Counts,
    /// Rows that are the same on both sides and too many to hand out.
    pub left_out: usize,
    /// Rows that differ, explained or not, and are too many to hand out.
    pub left_out_differing: usize,
}

/// How many rows of a table are what.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub same: usize,
    pub explained: usize,
    pub different: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Nothing about the lab explains it.
    Different,
    /// It differs, and [`Row::why`] says what in the lab makes it so.
    Explained,
    Same,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub key: String,
    /// Its values, one for each column after the first; `None` when that side
    /// has no such row.
    pub device: Option<Vec<String>>,
    pub copy: Option<Vec<String>>,
    pub state: State,
    pub why: Option<String>,
}

/// What the lab itself knows about the copy, for the reasons.
struct Copy<'a> {
    node: &'a NodeView,
    /// The ports of its model.
    ports: &'a [String],
    /// The VLANs that were read from the copy and are active in it.
    vlans: BTreeSet<u64>,
    /// The nodes of the lab, for the routes learned from one of the others.
    nodes: &'a [Other],
}

/// Another node of the lab, as a neighbour that routes are learned from.
struct Other {
    name: String,
    addresses: Vec<String>,
    /// Where its own routes lead; `None` when nobody has read them.
    networks: Option<BTreeSet<(u32, u8)>>,
}

impl Copy<'_> {
    fn view(&self, name: &str) -> Option<&nocturne_netsim::IfView> {
        self.node
            .interfaces
            .iter()
            .find(|interface| ifname::same(&interface.name, name))
    }

    /// Whether its model has this port, or the one this sub-interface is on.
    fn has_port(&self, name: &str) -> bool {
        self.ports
            .iter()
            .any(|port| ifname::same(port, port_under(name)))
    }

    fn cabled(&self, name: &str) -> bool {
        self.view(name)
            .is_some_and(|interface| interface.link.is_some())
    }
}

fn is_vlan_interface(name: &str) -> Option<u64> {
    let long = ifname::long(name).to_ascii_lowercase();
    long.strip_prefix("vlan")?.trim().parse().ok()
}

fn is_port_channel(name: &str) -> Option<u64> {
    let long = ifname::long(name).to_ascii_lowercase();
    long.strip_prefix("port-channel")?.trim().parse().ok()
}

/// An interface's place among the others, and the interface itself: two
/// spellings of one name are one key, `Gi0/0.10` and `Gi0/0/10` are two.
type Name = (String, Vec<u64>, String);

fn name_key(name: &str) -> Name {
    let (kind, numbers) = ifname::sort_key(name);
    (kind, numbers, ifname::long(name).to_ascii_lowercase())
}

fn by_name(interfaces: &[Interface]) -> BTreeMap<Name, Interface> {
    interfaces
        .iter()
        .map(|interface| (name_key(&interface.name), interface.clone()))
        .collect()
}

/// Interfaces that are made by the configuration and are no ports.
pub fn is_virtual(name: &str) -> bool {
    let name = ifname::long(name).to_ascii_lowercase();
    ["vlan", "loopback", "port-channel", "tunnel", "bvi", "null"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}

/// `GigabitEthernet0/0` of `GigabitEthernet0/0.10`; any other name is its own.
fn port_under(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((port, number))
            if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            port
        }
        _ => name,
    }
}

/// Whether the configuration divides a port into this and others.
pub fn is_sub_interface(name: &str) -> bool {
    port_under(name) != name
}

// -------------------------------------------------------------------- tables

fn vlan_cells(vlan: &Vlan) -> Vec<String> {
    let mut ports: Vec<String> = vlan
        .interfaces
        .iter()
        .map(|name| ifname::short(name))
        .collect();
    ports.sort_by_key(|name| ifname::sort_key(name));
    vec![vlan.name.clone(), vlan.status.clone(), ports.join(", ")]
}

fn vlan_rows(device: &[Vlan], copy: &[Vlan], lab: &Copy) -> Vec<Row> {
    // The four every switch has say nothing about this one.
    let by_id = |vlans: &[Vlan]| -> BTreeMap<u64, Vlan> {
        vlans
            .iter()
            .filter_map(|vlan| Some((vlan.id?, vlan.clone())))
            .filter(|(id, _)| *id == 1 || !vlans::built_in(*id))
            .collect()
    };
    let (device, copy) = (by_id(device), by_id(copy));
    let ids: BTreeSet<u64> = device.keys().chain(copy.keys()).copied().collect();
    ids.into_iter()
        .map(|id| {
            let (theirs, ours) = (device.get(&id), copy.get(&id));
            let cells = (theirs.map(vlan_cells), ours.map(vlan_cells));
            let why = match (theirs, ours) {
                (Some(theirs), Some(ours)) if cells.0 != cells.1 => {
                    ports_the_model_lacks(theirs, ours, lab)
                }
                _ => None,
            };
            row(id.to_string(), cells, why)
        })
        .collect()
}

/// Two VLANs that would be the same if the simulated model had the ports.
fn ports_the_model_lacks(theirs: &Vlan, ours: &Vlan, lab: &Copy) -> Option<String> {
    let lacking: Vec<String> = theirs
        .interfaces
        .iter()
        .filter(|name| !is_virtual(name) && !lab.has_port(name))
        .map(|name| ifname::short(name))
        .collect();
    let mut without = theirs.clone();
    without
        .interfaces
        .retain(|name| is_virtual(name) || lab.has_port(name));
    (!lacking.is_empty() && vlan_cells(&without) == vlan_cells(ours)).then(|| {
        format!(
            "the simulated model does not have {}",
            crate::words::list(&lacking)
        )
    })
}

fn up_or_down(up: Option<bool>) -> &'static str {
    match up {
        Some(true) => "up",
        Some(false) => "down",
        None => "unknown",
    }
}

fn interface_cells(interface: &Interface) -> Vec<String> {
    let address = if interface.ipv4.is_empty() {
        "unassigned".to_string()
    } else {
        interface.ipv4.join(", ")
    };
    // `show ip interface brief`: the status is what the port says of itself,
    // the protocol whether anything gets through it.
    let status = match interface.admin_up {
        Some(false) => "administratively down",
        _ => up_or_down(interface.oper_up),
    };
    vec![
        address,
        status.to_string(),
        up_or_down(interface.oper_up).to_string(),
    ]
}

fn interface_rows(device: &[Interface], copy: &[Interface], lab: &Copy) -> Vec<Row> {
    let (device, copy) = (by_name(device), by_name(copy));
    let names: BTreeSet<&Name> = device.keys().chain(copy.keys()).collect();
    names
        .into_iter()
        .map(|name| {
            let (theirs, ours) = (device.get(name), copy.get(name));
            let key = theirs.or(ours).map(|i| i.name.clone()).unwrap_or_default();
            let cells = (theirs.map(interface_cells), ours.map(interface_cells));
            let why = (cells.0 != cells.1)
                .then(|| why_interface(theirs, ours, &copy, lab))
                .flatten();
            row(key, cells, why)
        })
        .collect()
}

/// What in the lab makes an interface of the copy differ from its device's.
fn why_interface(
    theirs: Option<&Interface>,
    ours: Option<&Interface>,
    copy: &BTreeMap<Name, Interface>,
    lab: &Copy,
) -> Option<String> {
    let (theirs, ours) = match (theirs, ours) {
        (Some(theirs), Some(ours)) => (theirs, ours),
        (Some(theirs), None) if !is_virtual(&theirs.name) && !lab.has_port(&theirs.name) => {
            return Some("the simulated model does not have it".into());
        }
        // A sub-interface is no port the model brought with it.
        (None, Some(ours))
            if !is_virtual(&ours.name)
                && !is_sub_interface(&ours.name)
                && lab.has_port(&ours.name) =>
        {
            return Some("only the simulated model has it".into());
        }
        _ => return None,
    };
    // Same address, set up the same way, up on the device and down here:
    // otherwise it is not (only) the lab that makes the difference.
    let only_down = theirs.ipv4 == ours.ipv4
        && theirs.admin_up == ours.admin_up
        && theirs.oper_up == Some(true)
        && ours.oper_up == Some(false);
    if !only_down {
        return None;
    }
    why_down(&ours.name, copy, lab)
}

/// Why an interface of the copy is down although nobody shut it down.
fn why_down(name: &str, copy: &BTreeMap<Name, Interface>, lab: &Copy) -> Option<String> {
    if let Some(vlan) = is_vlan_interface(name) {
        // The VLAN itself must be there: without it the interface is down
        // because the copy is not a true one, and that is no excuse.
        return lab
            .vlans
            .contains(&vlan)
            .then(|| format!("no port that carries VLAN {vlan} is up in the lab"));
    }
    if let Some(group) = is_port_channel(name) {
        let members: Vec<&nocturne_netsim::IfView> = lab
            .node
            .interfaces
            .iter()
            .filter(|interface| interface.mode == format!("channel {group}"))
            .collect();
        let up = |interface: &&nocturne_netsim::IfView| {
            copy.get(&name_key(&interface.name))
                .is_some_and(|read| read.oper_up == Some(true))
        };
        return (!members.is_empty() && !members.iter().any(up))
            .then(|| "none of its ports is up in the lab".to_string());
    }
    // A sub-interface is as up as the port it is on.
    let port = port_under(name);
    (lab.has_port(port) && !lab.cabled(port))
        .then(|| "nothing is cabled to it in the lab".to_string())
}

/// `10.10.20.0/24` as numbers, to sort by and to look an address up in.
fn network(prefix: &str) -> Option<(u32, u8)> {
    let (address, length) = prefix.split_once('/')?;
    let address: Ipv4Addr = address.trim().parse().ok()?;
    let length: u8 = length.trim().parse().ok().filter(|length| *length <= 32)?;
    Some((u32::from(address), length))
}

fn covers(prefix: &str, address: &str) -> bool {
    let (Some((net, length)), Ok(address)) = (network(prefix), address.parse::<Ipv4Addr>()) else {
        return false;
    };
    let mask = u32::MAX.checked_shl(32 - u32::from(length)).unwrap_or(0);
    net & mask == u32::from(address) & mask
}

fn route_cells(routes: &[&Route]) -> Vec<String> {
    let join = |of: &dyn Fn(&Route) -> String| {
        let mut values: Vec<String> = Vec::new();
        for route in routes {
            let value = of(route);
            if !value.is_empty() && !values.contains(&value) {
                values.push(value);
            }
        }
        values.join(", ")
    };
    vec![
        join(&|route| route.protocol.clone()),
        join(&|route| match (route.distance, route.metric) {
            (Some(distance), Some(metric)) => format!("{distance}/{metric}"),
            _ => String::new(),
        }),
        join(&|route| route.next_hop.clone()),
        join(&|route| ifname::long(&route.interface)),
    ]
}

/// A route is known by where it leads, in which table.
fn by_prefix(routes: &[Route]) -> BTreeMap<(String, Option<(u32, u8)>, String), Vec<&Route>> {
    let mut known: BTreeMap<_, Vec<&Route>> = BTreeMap::new();
    for route in routes {
        // The device's own addresses: older IOS versions do not list them, and
        // the network beside each says the same.
        if route.protocol == "local" {
            continue;
        }
        known
            .entry((
                route.vrf.clone(),
                network(&route.prefix),
                route.prefix.clone(),
            ))
            .or_default()
            .push(route);
    }
    for same_prefix in known.values_mut() {
        same_prefix.sort_by(|a, b| (&a.next_hop, &a.interface).cmp(&(&b.next_hop, &b.interface)));
    }
    known
}

fn route_rows(
    device: &[Route],
    copy: &[Route],
    interfaces: &[Row],
    addresses: &[Interface],
    lab: &Copy,
) -> Vec<Row> {
    let (device, copy) = (by_prefix(device), by_prefix(copy));
    let keys: BTreeSet<_> = device.keys().chain(copy.keys()).collect();
    keys.into_iter()
        .map(|key| {
            let (theirs, ours) = (device.get(key), copy.get(key));
            let cells = (
                theirs.map(|routes| route_cells(routes)),
                ours.map(|routes| route_cells(routes)),
            );
            let why = match theirs {
                Some(theirs) if cells.0 != cells.1 => why_route(
                    theirs,
                    ours.map(Vec::as_slice).unwrap_or_default(),
                    interfaces,
                    addresses,
                    lab,
                ),
                _ => None,
            };
            let (vrf, _, prefix) = key;
            let name = if vrf.is_empty() {
                prefix.clone()
            } else {
                format!("{prefix} (VRF {vrf})")
            };
            row(name, cells, why)
        })
        .collect()
}

/// What in the lab makes the copy go without a route its device has.
fn why_route(
    theirs: &[&Route],
    ours: &[&Route],
    interfaces: &[Row],
    addresses: &[Interface],
    lab: &Copy,
) -> Option<String> {
    let route = theirs.first()?;
    if !route.vrf.is_empty() {
        return Some("the simulated device has one routing table and no VRF".into());
    }
    // The interface it leaves by, and whether the lab is why it is down.
    let down = |name: &str| {
        interfaces
            .iter()
            .find(|row| ifname::same(&row.key, name))
            .filter(|row| row.state == State::Explained)
            .map(|row| row.key.clone())
    };
    match route.protocol.as_str() {
        "connected" => down(&route.interface).map(|name| format!("{name} is down in the lab")),
        "static" => {
            let towards = addresses.iter().find(|interface| {
                interface
                    .ipv4
                    .iter()
                    .any(|address| covers(address, &route.next_hop))
            });
            let name = towards
                .map(|interface| interface.name.as_str())
                .unwrap_or(&route.interface);
            down(name).map(|name| format!("it leads through {name}, which is down in the lab"))
        }
        // Learned from other routers: every way the copy goes without needs a
        // reason of its own.
        _ => {
            let mut reasons = theirs
                .iter()
                .filter(|route| !ours.iter().any(|own| own.next_hop == route.next_hop))
                .map(|route| {
                    // Who is not there says more than the port that is down
                    // because of it.
                    why_not_learned(route, lab).or_else(|| {
                        down(&route.interface).map(|name| format!("{name} is down in the lab"))
                    })
                });
            let first = reasons.next()??;
            reasons.all(|reason| reason.is_some()).then_some(first)
        }
    }
}

/// Why the lab keeps the copy from learning a route: the router it comes from
/// was not copied, or has it no more than the copy. A router that is in the
/// lab and has the route ought to have passed it on, and that is no excuse:
/// the two do not speak to each other there as they do in the network.
fn why_not_learned(route: &Route, lab: &Copy) -> Option<String> {
    if route.next_hop.is_empty() {
        return None;
    }
    let from = &route.next_hop;
    let Some(other) = lab
        .nodes
        .iter()
        .filter(|other| other.name != lab.node.name)
        .find(|other| other.addresses.contains(from))
    else {
        return Some(format!(
            "it was learned from {from}, and no device in the lab has that address"
        ));
    };
    let known = other.networks.as_ref()?;
    (!known.contains(&network(&route.prefix)?)).then(|| {
        format!(
            "it was learned from {}, which does not have it in the lab either",
            other.name
        )
    })
}

fn row(
    key: String,
    (device, copy): (Option<Vec<String>>, Option<Vec<String>>),
    why: Option<String>,
) -> Row {
    let state = match (&why, device == copy) {
        (_, true) => State::Same,
        (Some(_), false) => State::Explained,
        (None, false) => State::Different,
    };
    Row {
        key,
        device,
        copy,
        state,
        why: why.filter(|_| state == State::Explained),
    }
}

fn table(
    kind: Kind,
    command: &'static str,
    at: (Option<i64>, Option<i64>),
    rows: Vec<Row>,
) -> Table {
    let columns = match kind {
        Kind::Vlans => vec!["VLAN", "Name", "Status", "Ports"],
        Kind::Interfaces => vec!["Interface", "Address", "Status", "Protocol"],
        _ => vec![
            "Network",
            "From",
            "Distance/metric",
            "Next hop",
            "Interface",
        ],
    };
    let mut counts = Counts::default();
    for row in &rows {
        match row.state {
            State::Same => counts.same += 1,
            State::Explained => counts.explained += 1,
            State::Different => counts.different += 1,
        }
    }
    let mut rows = rows;
    // A stable sort: within each state the rows stay in the table's order.
    rows.sort_by_key(|row| row.state);
    // What differs comes first, and of that the first five hundred: a copy
    // that took nothing of a device with a full table of routes differs in
    // all of them, and nobody reads that as a list.
    let differing = counts.different + counts.explained;
    let left_out_differing = differing.saturating_sub(DIFFERING);
    rows.drain(DIFFERING.min(differing)..differing);
    let left_out = rows.len().saturating_sub(ROWS);
    rows.truncate(ROWS);
    Table {
        kind,
        command,
        columns,
        device_at: at.0,
        copy_at: at.1,
        rows,
        counts,
        left_out,
        left_out_differing,
    }
}

/// The three tables of a device and its copy, from what was last read of each.
fn tables(device: &Read, copy: &Read, lab: &Copy) -> Vec<Table> {
    let both = |kind| Some((device.get(&kind)?, copy.get(&kind)?));
    let interfaces = both(Kind::Interfaces)
        .map(|(theirs, ours)| interface_rows(&theirs.typed(), &ours.typed(), lab))
        .unwrap_or_default();
    let addresses: Vec<Interface> = device
        .get(&Kind::Interfaces)
        .map(Stored::typed)
        .unwrap_or_default();
    TABLES
        .into_iter()
        .filter(|(kind, _)| {
            // A router has no VLANs to read on either side: that is no table
            // with two unknowns, it is no table.
            *kind != Kind::Vlans || device.contains_key(kind) || copy.contains_key(kind)
        })
        .map(|(kind, command)| {
            let rows = match (kind, both(kind)) {
                (_, None) => Vec::new(),
                (Kind::Vlans, Some((theirs, ours))) => {
                    vlan_rows(&theirs.typed(), &ours.typed(), lab)
                }
                (Kind::Interfaces, Some(_)) => interfaces.clone(),
                (_, Some((theirs, ours))) => {
                    route_rows(&theirs.typed(), &ours.typed(), &interfaces, &addresses, lab)
                }
            };
            let at = |side: &Read| side.get(&kind).map(|stored| stored.collected_at);
            table(kind, command, (at(device), at(copy)), rows)
        })
        .collect()
}

// ----------------------------------------------------------------- the lab's

type Read = BTreeMap<Kind, Stored>;

fn read_of(app: &App, device_id: Option<&str>) -> AppResult<Read> {
    let mut read = Read::new();
    let Some(device_id) = device_id else {
        return Ok(read);
    };
    for (kind, _) in TABLES {
        if let Some(stored) = collect::latest(app, device_id, kind)? {
            read.insert(kind, stored);
        }
    }
    Ok(read)
}

/// The VLANs a port of the copy could carry.
fn active_vlans(copy: &Read) -> BTreeSet<u64> {
    let vlans: Vec<Vlan> = copy
        .get(&Kind::Vlans)
        .map(Stored::typed)
        .unwrap_or_default();
    vlans
        .into_iter()
        .filter(|vlan| !vlans::suspended(&vlan.status))
        .filter_map(|vlan| vlan.id)
        .collect()
}

/// The nodes of a lab, each with its addresses and where it has routes to.
fn others(
    app: &App,
    nodes: &[NodeView],
    device_ids: &BTreeMap<String, String>,
) -> AppResult<Vec<Other>> {
    nodes
        .iter()
        .map(|node| {
            let read = match device_ids.get(&node.name) {
                Some(id) => collect::latest(app, id, Kind::Routes)?,
                None => None,
            };
            Ok(Other {
                addresses: node
                    .interfaces
                    .iter()
                    .filter_map(|interface| {
                        Some(interface.ip.as_deref()?.split('/').next()?.into())
                    })
                    .collect(),
                networks: read.map(|stored| {
                    stored
                        .typed::<Route>()
                        .iter()
                        .filter_map(|route| network(&route.prefix))
                        .collect()
                }),
                name: node.name.clone(),
            })
        })
        .collect()
}

/// A lab whose copies are held beside their devices. What they have in common
/// is read once: each node's routes are asked for by the comparison of every
/// other one.
pub struct Beside {
    record: LabRecord,
    nodes: Vec<NodeView>,
    device_ids: BTreeMap<String, String>,
    others: Vec<Other>,
}

impl Beside {
    pub fn read(app: &App, lab_id: &str) -> AppResult<Beside> {
        let nodes = api::read(app, lab_id, |sim| Ok(sim.snapshot().nodes))?;
        Beside::of(app, lab_id, nodes)
    }

    fn of(app: &App, lab_id: &str, nodes: Vec<NodeView>) -> AppResult<Beside> {
        let device_ids = devices::device_ids(app, lab_id)?;
        Ok(Beside {
            record: model::load(app, lab_id)?,
            others: others(app, &nodes, &device_ids)?,
            nodes,
            device_ids,
        })
    }

    /// The copy `name`, as the lab writes it, beside its device.
    pub fn compare(&self, app: &App, name: &str) -> AppResult<Comparison> {
        let view = self
            .nodes
            .iter()
            .find(|view| view.name == name)
            .ok_or_else(|| AppError::not_found(format!("there is no `{name}` in this lab")))?;
        let Some(of) = self.record.copies.get(&view.name).cloned() else {
            return Err(AppError::invalid(format!(
                "`{}` is not a copy of a real device, so there is nothing to compare it with",
                view.name
            )));
        };
        // It may have been renamed since, or taken out of the inventory.
        let device = nocturne_app::inventory::get(app, &of.device_id).ok();
        let sides = (
            Side {
                device_id: device.as_ref().map(|device| device.id.clone()),
                name: device
                    .map(|device| device.name)
                    .unwrap_or_else(|| of.device.clone()),
            },
            Side {
                device_id: self.device_ids.get(&view.name).cloned(),
                name: view.name.clone(),
            },
        );
        let device_read = read_of(app, sides.0.device_id.as_deref())?;
        let copy_read = read_of(app, sides.1.device_id.as_deref())?;
        let lab = Copy {
            node: view,
            ports: crate::ports::of_model(&view.model),
            vlans: active_vlans(&copy_read),
            nodes: &self.others,
        };
        let mut tables = tables(&device_read, &copy_read, &lab);
        // A router has no VLANs to hold side by side, unless its device had some.
        let had = |read: &Stored| !read.typed::<Vlan>().is_empty();
        if !devices::is_switch(&view.model) && !device_read.get(&Kind::Vlans).is_some_and(had) {
            tables.retain(|table| table.kind != Kind::Vlans);
        }
        Ok(Comparison {
            lab_id: self.record.id.clone(),
            node: view.name.clone(),
            of,
            device: sides.0,
            copy: sides.1,
            tables,
        })
    }
}

/// One copy beside its device.
fn compare(app: &App, lab_id: &str, node: &str) -> AppResult<Comparison> {
    let (name, nodes) = api::read(app, lab_id, |sim| {
        let id = api::node_of(sim, node)?;
        let nodes = sim.snapshot().nodes;
        let name = nodes.iter().find(|view| view.id == id);
        let name = name.map(|view| view.name.clone()).unwrap_or_default();
        Ok((name, nodes))
    })?;
    Beside::of(app, lab_id, nodes)?.compare(app, &name)
}

#[derive(Deserialize)]
struct CompareParams {
    lab_id: String,
    node: String,
}

pub fn init(router: &mut Router) {
    router.add(
        "labs.node.compare",
        |app: App, params: CompareParams| async move {
            compare(&app, &params.lab_id, &params.node)
        },
    );
}

#[cfg(test)]
mod tests {
    use nocturne_netsim::{CliKind, IfView, Light, NodeKind};

    use super::*;

    fn interface(name: &str, ip: &str, up: bool) -> Interface {
        Interface {
            name: name.into(),
            admin_up: Some(true),
            oper_up: Some(up),
            ipv4: (!ip.is_empty())
                .then(|| ip.to_string())
                .into_iter()
                .collect(),
            ..Interface::default()
        }
    }

    fn route(prefix: &str, protocol: &str, next_hop: &str, interface: &str) -> Route {
        Route {
            prefix: prefix.into(),
            protocol: protocol.into(),
            next_hop: next_hop.into(),
            interface: interface.into(),
            distance: Some(1),
            metric: Some(0),
            ..Route::default()
        }
    }

    fn vlan(id: u64, name: &str, ports: &[&str]) -> Vlan {
        Vlan {
            id: Some(id),
            name: name.into(),
            status: "active".into(),
            interfaces: ports.iter().map(|port| port.to_string()).collect(),
        }
    }

    fn seen(name: &str, link: Option<u32>, mode: &str) -> IfView {
        IfView {
            name: name.into(),
            short: ifname::short(name),
            link,
            admin_up: true,
            oper_up: false,
            light: Light::Off,
            ip: None,
            mode: mode.into(),
            description: String::new(),
        }
    }

    /// A layer-3 switch with one cabled port, two bundled ones and Vlan10.
    fn copy_node() -> NodeView {
        NodeView {
            id: 1,
            name: "CORE".into(),
            hostname: "CORE".into(),
            model: "switch-l3".into(),
            kind: NodeKind::L3Switch,
            x: 0.0,
            y: 0.0,
            powered: true,
            cli: CliKind::Ios,
            interfaces: vec![
                seen("GigabitEthernet1/0/1", Some(1), "trunk"),
                seen("GigabitEthernet1/0/2", None, "access 10"),
                seen("GigabitEthernet1/0/3", None, "channel 1"),
                seen("GigabitEthernet1/0/4", None, "channel 1"),
                seen("Port-channel1", None, "trunk"),
                seen("Vlan10", None, ""),
            ],
            mgmt_ip: None,
        }
    }

    fn lab(node: &NodeView) -> Copy<'_> {
        Copy {
            node,
            ports: crate::ports::of_model("switch-l3"),
            vlans: BTreeSet::from([1, 10]),
            nodes: &[],
        }
    }

    fn rows_by(rows: &[Row], state: State) -> Vec<(&str, Option<&str>)> {
        rows.iter()
            .filter(|row| row.state == state)
            .map(|row| (row.key.as_str(), row.why.as_deref()))
            .collect()
    }

    #[test]
    fn a_difference_the_lab_explains_is_told_from_one_it_does_not() {
        let node = copy_node();
        let lab = lab(&node);
        let device = [
            interface("GigabitEthernet1/0/1", "", true),
            interface("GigabitEthernet1/0/2", "", true),
            interface("Port-channel1", "", true),
            interface("Vlan10", "10.10.10.1/24", true),
            interface("Vlan20", "10.10.20.1/24", true),
            interface("Vlan30", "10.10.30.1/24", true),
            interface("Loopback0", "10.255.0.1/32", true),
            interface("TwentyFiveGigE1/1/1", "", true),
        ];
        let copy = [
            interface("GigabitEthernet1/0/1", "", true),
            interface("GigabitEthernet1/0/2", "", false),
            interface("GigabitEthernet1/0/3", "", false),
            interface("Port-channel1", "", false),
            interface("Vlan10", "10.10.10.1/24", false),
            interface("Vlan30", "10.10.30.1/24", false),
            interface("Loopback0", "10.255.0.9/32", true),
        ];
        let rows = interface_rows(&device, &copy, &lab);
        assert_eq!(
            rows_by(&rows, State::Same),
            [("GigabitEthernet1/0/1", None)]
        );
        assert_eq!(
            rows_by(&rows, State::Explained),
            [
                (
                    "GigabitEthernet1/0/2",
                    Some("nothing is cabled to it in the lab")
                ),
                (
                    "GigabitEthernet1/0/3",
                    Some("only the simulated model has it")
                ),
                ("Port-channel1", Some("none of its ports is up in the lab")),
                (
                    "TwentyFiveGigE1/1/1",
                    Some("the simulated model does not have it")
                ),
                (
                    "Vlan10",
                    Some("no port that carries VLAN 10 is up in the lab")
                ),
            ]
        );
        // Another address, an interface that is not there, and one that is
        // down because its VLAN is missing: nothing about a lab makes that.
        assert_eq!(
            rows_by(&rows, State::Different),
            [("Loopback0", None), ("Vlan20", None), ("Vlan30", None)]
        );

        let device_routes = [
            route("10.10.10.0/24", "connected", "", "Vlan10"),
            route("10.10.10.1/32", "local", "", "Vlan10"),
            route("10.10.20.0/24", "connected", "", "Vlan20"),
            route("10.50.0.0/16", "ospf", "10.0.0.2", "GigabitEthernet1/0/1"),
            route("0.0.0.0/0", "static", "10.10.10.254", ""),
            route("10.60.0.0/16", "static", "10.255.0.2", ""),
        ];
        let routes = route_rows(&device_routes, &[], &rows, &device, &lab);
        assert_eq!(
            rows_by(&routes, State::Explained),
            [
                (
                    "0.0.0.0/0",
                    Some("it leads through Vlan10, which is down in the lab")
                ),
                ("10.10.10.0/24", Some("Vlan10 is down in the lab")),
                (
                    "10.50.0.0/16",
                    Some("it was learned from 10.0.0.2, and no device in the lab has that address")
                ),
            ]
        );
        assert_eq!(
            rows_by(&routes, State::Different),
            [("10.10.20.0/24", None), ("10.60.0.0/16", None)],
            "a route is not excused by an interface the copy should have"
        );
    }

    #[test]
    fn a_route_that_a_neighbour_in_the_lab_has_is_not_excused() {
        let node = copy_node();
        let mut lab = lab(&node);
        let learned =
            |prefix: &str, next_hop: &str| route(prefix, "ospf", next_hop, "GigabitEthernet1/0/1");
        let device = [
            learned("10.50.0.0/16", "10.0.0.2"),
            learned("10.60.0.0/16", "10.0.0.2"),
            // Two ways, of which the lab has only one.
            learned("10.70.0.0/16", "10.0.0.2"),
            learned("10.70.0.0/16", "10.0.0.6"),
            learned("10.80.0.0/16", "10.0.0.10"),
        ];
        let copy = [learned("10.70.0.0/16", "10.0.0.2")];
        let other = |name: &str, address: &str, networks: Option<&[&str]>| Other {
            name: name.into(),
            addresses: vec![address.into()],
            networks: networks.map(|known| known.iter().filter_map(|net| network(net)).collect()),
        };
        let others = [
            other("DIST", "10.0.0.2", Some(&["10.50.0.0/16", "10.70.0.0/16"])),
            other("NEW", "10.0.0.10", None),
        ];
        lab.nodes = &others;
        let rows = route_rows(&device, &copy, &[], &[], &lab);
        assert_eq!(
            rows_by(&rows, State::Different),
            [("10.50.0.0/16", None), ("10.80.0.0/16", None)],
            "DIST has it and the copy does not; what NEW has nobody knows"
        );
        assert_eq!(
            rows_by(&rows, State::Explained),
            [
                (
                    "10.60.0.0/16",
                    Some("it was learned from DIST, which does not have it in the lab either")
                ),
                (
                    "10.70.0.0/16",
                    Some("it was learned from 10.0.0.6, and no device in the lab has that address")
                ),
            ]
        );
    }

    #[test]
    fn a_vlan_is_the_same_when_only_the_model_s_ports_are_missing() {
        let node = copy_node();
        let lab = lab(&node);
        let device = [
            vlan(1, "default", &["Gi1/0/5", "Gi1/0/6"]),
            vlan(10, "Staff", &["Gi1/0/2", "Gi2/0/2"]),
            vlan(20, "Guests", &["Gi1/0/7"]),
            vlan(998, "Two words", &[]),
            vlan(1002, "fddi-default", &[]),
        ];
        let copy = [
            vlan(1, "default", &["GigabitEthernet1/0/6", "Gi1/0/5"]),
            vlan(10, "Staff", &["Gi1/0/2"]),
            vlan(20, "Guests", &["Gi1/0/8"]),
            vlan(998, "VLAN0998", &[]),
        ];
        let rows = vlan_rows(&device, &copy, &lab);
        assert_eq!(rows_by(&rows, State::Same), [("1", None)]);
        assert_eq!(
            rows_by(&rows, State::Explained),
            [("10", Some("the simulated model does not have Gi2/0/2"))]
        );
        assert_eq!(
            rows_by(&rows, State::Different),
            [("20", None), ("998", None)],
            "a port in another VLAN and a lost name are the copy's own"
        );
    }

    #[test]
    fn what_was_never_read_is_unknown_and_not_different() {
        let node = copy_node();
        let lab = lab(&node);
        let stored = |kind: Kind, rows: Vec<serde_json::Value>| Stored {
            device_id: "d".into(),
            kind,
            collected_at: 7,
            source: "cli".into(),
            rows,
            unverified: false,
        };
        let device = Read::from([(
            Kind::Vlans,
            stored(Kind::Vlans, vec![serde_json::json!({"id": 10})]),
        )]);
        let found = tables(&device, &Read::new(), &lab);
        let vlans = &found[0];
        assert_eq!(
            (vlans.kind, vlans.device_at, vlans.copy_at),
            (Kind::Vlans, Some(7), None)
        );
        assert!(vlans.rows.is_empty());
        assert_eq!(vlans.counts, Counts::default());
        // Neither side was asked for VLANs: a router has no such table.
        let router = tables(&Read::new(), &Read::new(), &lab);
        assert_eq!(
            router.iter().map(|table| table.kind).collect::<Vec<_>>(),
            [Kind::Interfaces, Kind::Routes]
        );
    }

    #[test]
    fn a_long_table_leaves_out_only_what_is_the_same_and_counts_it() {
        let mut rows: Vec<Row> = (0..3_000)
            .map(|n| {
                row(
                    format!("10.{}.{}.0/24", n / 250, n % 250),
                    (Some(vec!["ospf".into()]), Some(vec!["ospf".into()])),
                    None,
                )
            })
            .collect();
        rows.push(row(
            "192.0.2.0/24".into(),
            (Some(vec!["static".into()]), None),
            None,
        ));
        let long = table(Kind::Routes, "show ip route", (Some(1), Some(2)), rows);
        assert_eq!(long.rows.len(), ROWS);
        assert_eq!(long.rows[0].key, "192.0.2.0/24", "what differs comes first");
        assert_eq!((long.counts.same, long.counts.different), (3_000, 1));
        assert_eq!(long.left_out, 3_001 - ROWS);
        assert_eq!(long.left_out_differing, 0);
    }

    #[test]
    fn of_what_differs_five_hundred_rows_are_handed_out_and_the_rest_is_counted() {
        let only_there = |n: usize, why: Option<&str>| {
            row(
                format!("10.{}.{}.0/24", n / 250, n % 250),
                (Some(vec!["bgp".into()]), None),
                why.map(str::to_string),
            )
        };
        let mut rows: Vec<Row> = (0..450).map(|n| only_there(n, None)).collect();
        rows.extend((450..1_200).map(|n| only_there(n, Some("nobody copied it"))));
        let same = Some(vec!["connected".to_string()]);
        rows.push(row("192.0.2.0/24".into(), (same.clone(), same), None));
        let long = table(Kind::Routes, "show ip route", (Some(1), Some(2)), rows);
        let of = |state| long.rows.iter().filter(|row| row.state == state).count();
        // What nothing explains comes before what the lab does, and what is
        // the same is still there.
        assert_eq!(
            (of(State::Different), of(State::Explained), of(State::Same)),
            (450, 50, 1)
        );
        assert_eq!((long.left_out_differing, long.left_out), (700, 0));
        assert_eq!((long.counts.different, long.counts.explained), (450, 750));
    }
}

#[cfg(test)]
mod zz_measure {
    use super::*;
    use serde_json::{Value, json};

    #[tokio::test]
    async fn sixty() {
        let mut builder = nocturne_app::testing::builder();
        crate::init(&mut builder);
        let app = builder.build().unwrap();
        let nodes: Vec<Value> = (1..=60)
            .map(|n| json!({"name": format!("R{n}"), "model": "router", "x": n * 10, "y": 0}))
            .collect();
        let spec: nocturne_netsim::LabSpec =
            serde_json::from_value(json!({"name": "sixty", "nodes": nodes, "links": []})).unwrap();
        let mut record = LabRecord {
            spec,
            ..LabRecord::default()
        };
        model::save(&app, &mut record).unwrap();
        devices::create(&app, &record, &BTreeMap::new()).unwrap();
        let ids = devices::device_ids(&app, &record.id).unwrap();
        assert_eq!(ids.len(), 60);
        let routes: Vec<Value> = (0..1_000)
            .map(|n| json!({"prefix": format!("10.{}.{}.0/24", n / 250, n % 250),
                "protocol": "ospf", "next_hop": "10.255.0.1", "interface": "GigabitEthernet0/0"}))
            .collect();
        for (name, id) in &ids {
            let of = CopyOf { device_id: id.clone(), device: name.clone(), ..CopyOf::default() };
            record.copies.insert(name.clone(), of);
            collect::store_many(&app, id, vec![(Kind::Routes, routes.clone()), (Kind::Interfaces, vec![])], "cli").unwrap();
        }
        model::save(&app, &mut record).unwrap();
        let at = std::time::Instant::now();
        for name in ids.keys() {
            compare(&app, &record.id, name).unwrap();
        }
        let before = at.elapsed();
        let at = std::time::Instant::now();
        let beside = Beside::read(&app, &record.id).unwrap();
        for name in ids.keys() {
            beside.compare(&app, name).unwrap();
        }
        println!("MEASURED before {before:?} now {:?}", at.elapsed());
    }
}
