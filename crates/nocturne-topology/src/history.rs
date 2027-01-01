//! What changed: snapshots of the physical graph, stored whenever its shape
//! changes, and the difference between two of them.
//!
//! Each network has a history of its own. A lab that is built, wired and thrown
//! away is not something that changed in the real network, and its snapshots do
//! not push the real network's out of the store.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::error::AppResult;
use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, inventory, settings};
use serde::{Deserialize, Serialize};

use crate::data;
use crate::graph::{self, Options};
use crate::model::{
    Graph, Layer, LinkKind, Network, Node, SETTINGS_SECTION, Settings, signature_of,
};

const COLLECTION: &str = "topology.snapshots";

/// Stands for every lab that was deleted before the networks were kept apart.
/// No lab has an empty id, and nothing is stored under this one.
const A_DELETED_LAB: &str = "";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapshotNode {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    pub kind: String,
    pub unmanaged: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapshotLink {
    /// The link's identity, independent of which end is `a`.
    pub signature: String,
    pub a_node: String,
    pub a_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub a_interface: Option<String>,
    pub b_node: String,
    pub b_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub b_interface: Option<String>,
    pub kind: String,
    pub confidence: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub id: String,
    pub at: i64,
    /// The lab this is a snapshot of; absent for the real network.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lab_id: Option<String>,
    /// It is of one network. Those stored before labs were kept apart have
    /// every network in one drawing; see [`take_apart`].
    pub apart: bool,
    pub nodes: Vec<SnapshotNode>,
    pub links: Vec<SnapshotLink>,
}

impl Snapshot {
    /// What the shape of the graph is, for "has anything changed".
    fn shape(&self) -> String {
        let mut nodes: Vec<&str> = self.nodes.iter().map(|node| node.id.as_str()).collect();
        nodes.sort_unstable();
        let mut links: Vec<&str> = self
            .links
            .iter()
            .map(|link| link.signature.as_str())
            .collect();
        links.sort_unstable();
        format!("{}|{}", nodes.join(","), links.join(","))
    }
}

fn lab_id_of(network: &Network) -> Option<String> {
    network.as_ref().map(|lab| lab.lab_id.clone())
}

/// The graph as snapshots, one of each network in it and always one of the
/// real one: that it had nothing in it yet is where its history starts.
fn of(graph: &Graph) -> Vec<Snapshot> {
    let nodes: BTreeMap<&str, &Node> = graph
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let name_of = |id: &str| {
        nodes
            .get(id)
            .map_or_else(|| id.to_string(), |node| node.name.clone())
    };
    let network_of = |id: &str| nodes.get(id).and_then(|node| lab_id_of(&node.network));
    let mut networks: BTreeSet<Option<String>> = BTreeSet::from([None]);
    networks.extend(graph.nodes.iter().map(|node| lab_id_of(&node.network)));
    networks
        .into_iter()
        .map(|lab_id| Snapshot {
            id: String::new(),
            at: graph.generated_at,
            apart: true,
            nodes: graph
                .nodes
                .iter()
                .filter(|node| lab_id_of(&node.network) == lab_id)
                .map(|node| SnapshotNode {
                    id: node.id.clone(),
                    name: node.name.clone(),
                    device_id: node.device_id.clone(),
                    kind: node.kind.as_str().to_string(),
                    unmanaged: node.unmanaged,
                })
                .collect(),
            links: graph
                .links
                .iter()
                .filter(|link| network_of(&link.a.node) == lab_id)
                .map(|link| SnapshotLink {
                    signature: link.signature(),
                    a_node: link.a.node.clone(),
                    a_name: name_of(&link.a.node),
                    a_interface: link.a.interface.clone(),
                    b_node: link.b.node.clone(),
                    b_name: name_of(&link.b.node),
                    b_interface: link.b.interface.clone(),
                    kind: link.kind.as_str().to_string(),
                    confidence: link.confidence.as_str().to_string(),
                })
                .collect(),
            lab_id,
        })
        .collect()
}

/// Every stored snapshot, oldest first.
pub fn snapshots(app: &App) -> AppResult<Vec<Snapshot>> {
    let mut stored: Vec<Snapshot> = app.store().list(COLLECTION)?;
    if stored.iter().any(|snapshot| !snapshot.apart) {
        stored = take_apart(app, stored)?;
    }
    stored.sort_by(|a, b| a.at.cmp(&b.at).then(a.id.cmp(&b.id)));
    Ok(stored)
}

/// Turn snapshots that have every network in one drawing into one of each.
///
/// Compared as they are, the first snapshot of the real network alone would
/// say that every device of a lab had been taken out of it. The ids are made
/// from the old one, so doing this twice stores the same thing twice.
fn take_apart(app: &App, stored: Vec<Snapshot>) -> AppResult<Vec<Snapshot>> {
    let mut networks: BTreeMap<String, Option<String>> =
        inventory::list(app, &inventory::DeviceFilter::default())?
            .into_iter()
            .map(|row| (row.device.id.clone(), row.device.network()))
            .collect();
    // A device that is gone from the inventory cannot be asked where it was.
    // One that any snapshot has on a wire of a lab was in a lab, and its going
    // is no change in the real network; any other stays in the real past.
    for link in stored.iter().flat_map(|snapshot| &snapshot.links) {
        if link.kind == LinkKind::Lab.as_str() {
            for device_id in [&link.a_node, &link.b_node] {
                networks
                    .entry(device_id.clone())
                    .or_insert_with(|| Some(A_DELETED_LAB.to_string()));
            }
        }
    }
    // By id: a part may be stored from a time that was cut off.
    let mut apart = BTreeMap::new();
    for snapshot in stored {
        if snapshot.apart {
            apart.insert(snapshot.id.clone(), snapshot);
            continue;
        }
        let mut present: BTreeSet<Option<String>> = BTreeSet::from([None]);
        present.extend(
            snapshot
                .nodes
                .iter()
                .filter_map(|node| networks.get(node.device_id.as_ref()?).cloned())
                .filter(|network| network.as_deref() != Some(A_DELETED_LAB)),
        );
        // The real part has the id of the whole and takes its place, so it is
        // written last: whoever is cut off before that starts again from it.
        for lab_id in present.into_iter().rev() {
            let part = part_of(&snapshot, lab_id, &networks);
            app.store().put(COLLECTION, &part.id, &part)?;
            apart.insert(part.id.clone(), part);
        }
    }
    Ok(apart.into_values().collect())
}

/// What one network has of a snapshot of all of them.
fn part_of(
    whole: &Snapshot,
    lab_id: Option<String>,
    networks: &BTreeMap<String, Option<String>>,
) -> Snapshot {
    let devices: BTreeMap<&str, Option<&str>> = whole
        .nodes
        .iter()
        .filter_map(|node| {
            let device_id = node.device_id.as_ref()?;
            let network = networks.get(device_id).and_then(Option::as_deref);
            Some((node.id.as_str(), network))
        })
        .collect();
    let this = lab_id.as_deref();
    // What is no device is where the devices that report it are.
    let within = |link: &SnapshotLink| match (
        devices.get(link.a_node.as_str()),
        devices.get(link.b_node.as_str()),
    ) {
        (Some(one), Some(other)) => *one == this && *other == this,
        (Some(one), None) | (None, Some(one)) => *one == this,
        (None, None) => this.is_none(),
    };
    let own_id = |id: &str| match this {
        Some(lab_id) if !devices.contains_key(id) => format!("{id}@{lab_id}"),
        _ => id.to_string(),
    };
    let links: Vec<SnapshotLink> = whole
        .links
        .iter()
        .filter(|link| within(link))
        .map(|link| {
            let (a_node, b_node) = (own_id(&link.a_node), own_id(&link.b_node));
            SnapshotLink {
                signature: signature_of(
                    &link.kind,
                    (&a_node, link.a_interface.as_deref()),
                    (&b_node, link.b_interface.as_deref()),
                ),
                a_node,
                b_node,
                ..link.clone()
            }
        })
        .collect();
    let linked: BTreeSet<&str> = links
        .iter()
        .flat_map(|link| [link.a_node.as_str(), link.b_node.as_str()])
        .collect();
    let nodes = whole
        .nodes
        .iter()
        .filter(|node| match devices.get(node.id.as_str()) {
            Some(network) => *network == this,
            None => linked.contains(own_id(&node.id).as_str()),
        })
        .map(|node| SnapshotNode {
            id: own_id(&node.id),
            ..node.clone()
        })
        .collect();
    Snapshot {
        id: match this {
            Some(lab_id) => format!("{}@{lab_id}", whole.id),
            None => whole.id.clone(),
        },
        at: whole.at,
        apart: true,
        nodes,
        links,
        lab_id,
    }
}

/// Store a snapshot of the physical graph of every network whose shape has
/// changed since its last one. Returns whether anything was stored.
pub async fn record(app: &App) -> AppResult<bool> {
    let config: Settings = settings::get(app, SETTINGS_SECTION)?;
    let graph = graph::build(
        app,
        &Options {
            layer: Layer::Physical,
            ..Options::default()
        },
    )
    .await?;
    let mut stored: BTreeMap<Option<String>, Vec<Snapshot>> = BTreeMap::new();
    for snapshot in snapshots(app)? {
        stored
            .entry(snapshot.lab_id.clone())
            .or_default()
            .push(snapshot);
    }
    let mut changed = false;
    for mut snapshot in of(&graph) {
        let before = stored.remove(&snapshot.lab_id).unwrap_or_default();
        if before
            .last()
            .is_some_and(|previous| previous.shape() == snapshot.shape())
        {
            continue;
        }
        snapshot.id = new_id();
        // Two snapshots in the same millisecond cannot be told apart by
        // `since`, so the clock is nudged forward rather than allowed to
        // collide.
        snapshot.at = match before.last() {
            Some(previous) => now_ms().max(previous.at + 1),
            None => now_ms(),
        };
        app.store().put(COLLECTION, &snapshot.id, &snapshot)?;
        changed = true;
        let keep = config.max_snapshots.max(2) as usize;
        if before.len() + 1 > keep {
            for old in &before[..before.len() + 1 - keep] {
                app.store().delete(COLLECTION, &old.id)?;
            }
        }
    }
    // What is left are labs that no longer exist. Nobody can ask what changed
    // in them.
    for old in stored.into_values().flatten() {
        app.store().delete(COLLECTION, &old.id)?;
    }
    Ok(changed)
}

#[derive(Debug, Default, Deserialize)]
pub struct Params {
    pub since: i64,
    /// The lab to answer for. Without one the real network answers.
    #[serde(default)]
    pub lab_id: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Changes {
    pub since: i64,
    /// Which network this is about: `null` is the real one.
    pub network: Network,
    /// The other networks in which something changed since then.
    pub also_in: Vec<Network>,
    /// The snapshot the comparison started from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_at: Option<i64>,
    pub snapshots: usize,
    pub nodes_added: Vec<SnapshotNode>,
    pub nodes_removed: Vec<SnapshotNode>,
    pub links_added: Vec<SnapshotLink>,
    pub links_removed: Vec<SnapshotLink>,
    /// What the comparison could and could not say.
    pub notes: Vec<String>,
}

impl Changes {
    fn anything(&self) -> bool {
        !self.nodes_added.is_empty()
            || !self.nodes_removed.is_empty()
            || !self.links_added.is_empty()
            || !self.links_removed.is_empty()
    }
}

/// What appeared and disappeared in one network since a moment in time.
pub async fn changes(app: &App, params: &Params) -> AppResult<Changes> {
    let networks = data::inhabited(app).await?;
    let stored = snapshots(app)?;
    let mut answers: Vec<Changes> = networks
        .into_iter()
        .map(|network| compare(&stored, network, params.since))
        .collect();
    if answers.first().is_none_or(|first| first.network.is_some()) {
        // Nothing real is left in the inventory. That all of it was taken out
        // since is what changed in the real network, and no lab says so.
        let real = compare(&stored, None, params.since);
        if real.anything() {
            answers.insert(0, real);
        }
    }
    let lab_id = params.lab_id.as_deref().map(str::trim);
    let asked = match lab_id.filter(|lab_id| !lab_id.is_empty()) {
        Some(lab_id) => Some(
            answers
                .iter()
                .position(|answer| lab_id_of(&answer.network).as_deref() == Some(lab_id))
                .ok_or_else(|| data::no_such_lab(lab_id))?,
        ),
        // The real network is asked first. Only where there is none is it a
        // lab, and then one that has something to tell.
        None if answers.first().is_some_and(|first| first.network.is_none()) => Some(0),
        None => answers
            .iter()
            .position(Changes::anything)
            .or_else(|| (!answers.is_empty()).then_some(0)),
    };
    let Some(asked) = asked else {
        return Ok(compare(&stored, None, params.since));
    };
    let mut answer = answers.remove(asked);
    answer.also_in = answers
        .into_iter()
        .filter(Changes::anything)
        .map(|other| other.network)
        .collect();
    Ok(answer)
}

/// The snapshot of a network at or before `since` against its newest one.
fn compare(all: &[Snapshot], network: Network, since: i64) -> Changes {
    let lab_id = lab_id_of(&network);
    let stored: Vec<&Snapshot> = all
        .iter()
        .filter(|snapshot| snapshot.lab_id == lab_id)
        .collect();
    let mut changes = Changes {
        since,
        network,
        also_in: Vec::new(),
        from_at: None,
        to_at: None,
        snapshots: stored.len(),
        nodes_added: Vec::new(),
        nodes_removed: Vec::new(),
        links_added: Vec::new(),
        links_removed: Vec::new(),
        notes: Vec::new(),
    };
    let Some(latest) = stored.last() else {
        changes.notes.push(
            "no topology snapshot has been stored yet; one is stored the first time the graph \
             changes after a collection"
                .to_string(),
        );
        return changes;
    };
    changes.to_at = Some(latest.at);
    let earlier = stored.iter().rev().find(|snapshot| snapshot.at <= since);
    let from = match earlier {
        Some(from) => from,
        None => {
            changes.notes.push(format!(
                "no snapshot is as old as the time asked for; the oldest one kept is from {}",
                crate::export::timestamp(stored[0].at)
            ));
            &stored[0]
        }
    };
    changes.from_at = Some(from.at);
    if from.at == latest.at {
        changes
            .notes
            .push("the graph has not changed since then".to_string());
        return changes;
    }

    let before: BTreeMap<&str, &SnapshotNode> = from
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let after: BTreeMap<&str, &SnapshotNode> = latest
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    changes.nodes_added = after
        .iter()
        .filter(|(id, _)| !before.contains_key(*id))
        .map(|(_, node)| (*node).clone())
        .collect();
    changes.nodes_removed = before
        .iter()
        .filter(|(id, _)| !after.contains_key(*id))
        .map(|(_, node)| (*node).clone())
        .collect();

    let before_links: BTreeMap<&str, &SnapshotLink> = from
        .links
        .iter()
        .map(|link| (link.signature.as_str(), link))
        .collect();
    let after_links: BTreeMap<&str, &SnapshotLink> = latest
        .links
        .iter()
        .map(|link| (link.signature.as_str(), link))
        .collect();
    changes.links_added = after_links
        .iter()
        .filter(|(signature, _)| !before_links.contains_key(*signature))
        .map(|(_, link)| (*link).clone())
        .collect();
    changes.links_removed = before_links
        .iter()
        .filter(|(signature, _)| !after_links.contains_key(*signature))
        .map(|(_, link)| (*link).clone())
        .collect();
    changes
}
