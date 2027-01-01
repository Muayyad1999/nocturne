//! `labs.twin`: a lab built from real devices.
//!
//! Nodes come from what was read of the devices' facts and interfaces, links
//! from their neighbours, VLANs from their VLAN tables, and each node's
//! startup configuration from the device's latest backup, **as far as the
//! simulator accepts it**. What was never read or backed up is read and
//! backed up now, so that nobody has to know what a copy is made of; then the
//! lab is started, and each copy is logged in to, read, backed up and held
//! beside its device.
//!
//! The result says, per node, which model it was put on, every configuration
//! line the simulated device refused, and what else of the device the copy
//! does not have, so nobody has to guess how faithful the twin is. The lab
//! keeps the real lines; the refused lines in the result have their secrets
//! hidden, because the result is the job's record, kept and shown to people.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::collect::{self, ProblemCode};
use nocturne_app::jobs::{self, JobCtx, JobSpec};
use nocturne_app::model::{Device, Transport};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult, Router, inventory, profiles};
use nocturne_drivers::hier::Syntax;
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Facts, Interface, Kind, Neighbor, Vlan};
use nocturne_netsim::{
    CableKind, CliKind, Endpoint, Lab, LabSpec, LinkSpec, ModelInfo, NodeSpec, catalog,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::RejectedLine;
use crate::compare::{self, Counts, is_virtual};
use crate::devices::NETWORK_PROFILE;
use crate::model::{self, CopyOf, LabRecord};
use crate::ready::{self, Reading, Target};
use crate::redact::Redaction;
use crate::{api, runtime, vlans, words};

/// What the job does, in this order. Its `done` counts these, so a screen can
/// show them as lines that fill in; `ui/src/pages/lab/twin.ts` has the same
/// seven.
const STEPS: u64 = 7;
const READ: u64 = 0;
const BACK_UP: u64 = 1;
const BUILD: u64 = 2;
const START: u64 = 3;
const READ_COPIES: u64 = 4;
const BACK_UP_COPIES: u64 = 5;
const COMPARE: u64 = 6;

/// What a copy is made of, and what it is compared by afterwards.
const KINDS: [Kind; 5] = [
    Kind::Facts,
    Kind::Interfaces,
    Kind::Neighbors,
    Kind::Vlans,
    Kind::Routes,
];

/// Why a device of a lab is not copied.
const SIMULATED: &str = "it is a simulated device already; copy the real one instead";

#[derive(Deserialize)]
struct TwinParams {
    #[serde(default)]
    device_ids: Vec<String>,
    #[serde(default)]
    name: Option<String>,
}

/// What became of one real device.
#[derive(Clone, Debug, Serialize)]
pub struct TwinNode {
    pub device_id: String,
    pub device: String,
    /// The node's name in the lab.
    pub node: String,
    /// The catalog model it was put on, and what the catalog calls it.
    pub model: String,
    pub model_label: String,
    /// Where the configuration came from: `running` or `startup`.
    pub config_source: String,
    /// Since when the device's backups have had this configuration, and when
    /// its interfaces were last read.
    pub config_at: i64,
    pub read_at: i64,
    pub config_lines: usize,
    pub accepted: usize,
    /// Every line the simulated device refused, with what it said; their
    /// secrets are placeholders.
    pub rejected: Vec<RejectedLine>,
    /// What else of the device the copy does not have, each in words (see
    /// [`CopyOf::missing`]): whoever says "207 of 207 lines" says these too.
    pub missing: Vec<String>,
    /// Real interfaces the chosen model has.
    pub interfaces_mapped: Vec<String>,
    /// Real interfaces no model in the catalog has: anything configured on
    /// them is lost.
    pub interfaces_unmapped: Vec<String>,
    /// What came of logging in to the copy; `None` when the lab did not start.
    pub copy: Option<TwinCopy>,
}

/// A copy after the start: whether it can be worked with.
#[derive(Clone, Debug, Serialize)]
pub struct TwinCopy {
    #[serde(flatten)]
    pub reading: Reading,
    /// Why it has no backup of its own yet; `None` when it has one.
    pub not_backed_up: Option<String>,
    /// How each of its tables compares with the device's.
    pub tables: Vec<TwinTable>,
}

/// One table of a copy beside its device's, counted; `labs.node.compare` has
/// the rows.
#[derive(Clone, Debug, Serialize)]
pub struct TwinTable {
    pub kind: Kind,
    pub command: &'static str,
    /// Both were read. With `false` there is nothing to compare, and the
    /// counts say nothing.
    pub known: bool,
    #[serde(flatten)]
    pub counts: Counts,
}

#[derive(Clone, Debug, Serialize)]
pub struct TwinRefusal {
    pub device_id: String,
    pub device: String,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TwinLink {
    pub a: String,
    pub a_interface: String,
    pub b: String,
    pub b_interface: String,
    /// Which neighbour table it came from.
    pub protocol: String,
}

/// A device's configuration as it was last backed up.
struct Config {
    text: String,
    source: String,
    at: i64,
}

struct Source {
    device: Device,
    /// The device type its configuration is written for, when it is known.
    profile: Option<String>,
    facts: Option<Facts>,
    interfaces: Vec<Interface>,
    read_at: i64,
    /// What the neighbour tables said; `Err` with the reason when they could
    /// not be read, which is not the same as having no neighbours.
    neighbors: Result<Vec<Neighbor>, String>,
    /// The same for the VLANs; `None` for a device that has none to read.
    vlans: Option<Result<Vec<Vlan>, String>>,
    config: Config,
}

/// The profile a device is set to, else the one detection found for it.
fn profile_of(app: &App, device: &Device) -> Option<String> {
    if !device.profile.is_empty() {
        return Some(device.profile.clone());
    }
    nocturne_app::inventory::state_of(app, &device.id)
        .ok()?
        .detected_profile
        .filter(|profile| !profile.is_empty())
}

/// The rows a device was last read to have, and when; `None` when never.
fn last_read<T: serde::de::DeserializeOwned>(
    app: &App,
    device_id: &str,
    kind: Kind,
) -> AppResult<Option<(Vec<T>, i64)>> {
    Ok(collect::latest(app, device_id, kind)?.map(|stored| (stored.typed(), stored.collected_at)))
}

/// Whether a device switches, and so has VLANs that are in no configuration.
fn switches(interfaces: &[Interface]) -> bool {
    interfaces.iter().any(|interface| {
        let mode = interface.mode.to_ascii_lowercase();
        ifname::long(&interface.name)
            .to_ascii_lowercase()
            .starts_with("vlan")
            || mode.starts_with("access")
            || mode.starts_with("trunk")
    })
}

/// What has to be read from a device before it can be copied. Nothing when
/// all a copy is made of is known; else everything of it that is not, for
/// there will be a session open anyway.
fn unread(app: &App, device_id: &str) -> AppResult<Vec<Kind>> {
    let mut missing = Vec::new();
    for kind in KINDS {
        // A device without a single interface was not read right.
        let known = collect::latest(app, device_id, kind)?
            .is_some_and(|stored| kind != Kind::Interfaces || !stored.rows.is_empty());
        if !known {
            missing.push(kind);
        }
    }
    let interfaces: Vec<Interface> = last_read(app, device_id, Kind::Interfaces)?
        .map(|(rows, _)| rows)
        .unwrap_or_default();
    let needed = missing.iter().any(|kind| match kind {
        Kind::Interfaces | Kind::Neighbors => true,
        Kind::Vlans => switches(&interfaces),
        // Without facts the device goes by its name here, and routes are only
        // compared: nobody has to wait for them at a device that is silent.
        _ => false,
    });
    Ok(if needed { missing } else { Vec::new() })
}

/// What a copy of a device will be, as far as its type says so before anything
/// is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Prospect {
    /// The simulator speaks the device's language.
    Working,
    /// A dialect of it: the copy has the lines the simulator understands.
    Partly,
    /// Another language: an empty device of its name.
    Empty,
    /// Nobody knows yet what kind of device it is.
    Unknown,
    /// There will be none, and `reason` says why.
    Nothing,
}

/// What one press would do with a device, and what would come of it.
#[derive(Debug, Serialize)]
struct Forecast {
    device_id: String,
    device: String,
    /// The operating system its type names; `None` while the type is unknown.
    os: Option<String>,
    copy: Prospect,
    /// The job signs in to it. It does not where everything a copy is made of
    /// was read and backed up before.
    signs_in: bool,
    reason: Option<String>,
}

/// The type says which language a device speaks, and the simulator speaks the
/// one of the profile its own devices are driven with.
fn prospect(app: &App, profile: Option<&str>) -> (Prospect, Option<String>) {
    let Some(platform) = profile.and_then(|id| profiles::platform(app, id).ok()) else {
        return (Prospect::Unknown, None);
    };
    let os = Some(platform.profile.os.clone()).filter(|os| !os.is_empty());
    let syntax = platform.profile.config.syntax;
    // A type somebody derived from it speaks it too.
    let mut next = Some(platform);
    while let Some(platform) = next {
        if platform.profile.id == NETWORK_PROFILE {
            return (Prospect::Working, os);
        }
        next = platform
            .profile
            .extends
            .as_deref()
            .and_then(|parent| profiles::platform(app, parent).ok());
    }
    let copy = match syntax {
        Syntax::Ios => Prospect::Partly,
        _ => Prospect::Empty,
    };
    (copy, os)
}

/// What [`twin`] would do with a device. It asks what the job itself asks, so
/// that what is said before the press is what happens after it.
fn forecast(app: &App, device: &Device) -> AppResult<Forecast> {
    let (copy, os) = prospect(app, profile_of(app, device).as_deref());
    let mut forecast = Forecast {
        device_id: device.id.clone(),
        device: device.name.clone(),
        os,
        copy,
        signs_in: false,
        reason: None,
    };
    if device.lab.is_some() {
        forecast.copy = Prospect::Nothing;
        forecast.reason = Some(SIMULATED.into());
    } else if !unread(app, &device.id)?.is_empty() || latest_config(app, &device.id).is_none() {
        if device.transport == Transport::None {
            forecast.copy = Prospect::Nothing;
            forecast.reason = Some(
                "it is only monitored: without a way to sign in, nobody can read what a copy is \
                 made of"
                    .into(),
            );
        } else {
            forecast.signs_in = true;
        }
    }
    Ok(forecast)
}

/// Read what is missing of one device. What went wrong, by kind; `Err` when
/// the device could not be read at all.
async fn read_source(
    app: &App,
    device: &Device,
    kinds: &[Kind],
) -> Result<BTreeMap<Kind, String>, String> {
    let snapshot = collect::run(app, &device.id, kinds)
        .await
        .map_err(|err| err.message)?;
    Ok(snapshot
        .problems
        .into_iter()
        .map(|problem| {
            let said = match problem.code {
                // A router is no switch: that it knows no VLANs is an answer.
                ProblemCode::Unsupported => String::new(),
                _ => problem.message,
            };
            (problem.kind, said)
        })
        .collect())
}

/// What came of reading and backing up a device just now.
#[derive(Default)]
struct Attempt {
    /// Kind → why it was not read; empty when the device has nothing of it.
    problems: BTreeMap<Kind, String>,
    /// Why nothing could be read at all.
    unreachable: Option<String>,
    not_backed_up: Option<String>,
}

impl Attempt {
    fn why(&self, kind: Kind) -> Option<&str> {
        self.problems
            .get(&kind)
            .map(String::as_str)
            .filter(|why| !why.is_empty())
            .or(self.unreachable.as_deref())
    }

    /// The device answered, and has nothing of the kind.
    fn has_none(&self, kind: Kind) -> bool {
        self.problems.get(&kind).is_some_and(String::is_empty)
    }
}

fn gather(app: &App, device: Device, attempt: &Attempt) -> Result<Source, TwinRefusal> {
    let refuse = |reason: String| refusal(&device, reason);
    let failed = |err: AppError| refusal(&device, err.message);
    let because = |why: Option<&str>| why.map(|why| format!(": {why}")).unwrap_or_default();

    let (interfaces, read_at) = last_read::<Interface>(app, &device.id, Kind::Interfaces)
        .map_err(failed)?
        .filter(|(rows, _)| !rows.is_empty())
        .ok_or_else(|| {
            refuse(format!(
                "its interfaces were never read, and could not be read now{}",
                because(attempt.why(Kind::Interfaces))
            ))
        })?;
    let config = latest_config(app, &device.id).ok_or_else(|| {
        refuse(format!(
            "it was never backed up, and could not be backed up now{}",
            because(attempt.not_backed_up.as_deref())
        ))
    })?;
    let facts = last_read::<Facts>(app, &device.id, Kind::Facts)
        .map_err(failed)?
        .and_then(|(rows, _)| rows.into_iter().next());
    let neighbors = match last_read(app, &device.id, Kind::Neighbors).map_err(failed)? {
        Some((rows, _)) => Ok(rows),
        None if attempt.has_none(Kind::Neighbors) => {
            Err("it cannot be asked for its neighbours".into())
        }
        None => Err(attempt
            .why(Kind::Neighbors)
            .unwrap_or("nobody has read them")
            .to_string()),
    };
    let vlans = match last_read(app, &device.id, Kind::Vlans).map_err(failed)? {
        Some((rows, _)) => Some(Ok(rows)),
        None if attempt.has_none(Kind::Vlans) || !switches(&interfaces) => None,
        None => Some(Err(attempt
            .why(Kind::Vlans)
            .unwrap_or("nobody has read them")
            .to_string())),
    };
    Ok(Source {
        profile: profile_of(app, &device),
        device,
        facts,
        interfaces,
        read_at,
        neighbors,
        vlans,
        config,
    })
}

fn refusal(device: &Device, reason: String) -> TwinRefusal {
    TwinRefusal {
        device_id: device.id.clone(),
        device: device.name.clone(),
        reason,
    }
}

fn latest_config(app: &App, device_id: &str) -> Option<Config> {
    for kind in ["running", "startup"] {
        if let Ok(Some(version)) = app.store().config_latest(device_id, kind)
            && let Ok((version, text)) = app.store().config_get(version.id)
            && !text.trim().is_empty()
        {
            return Some(Config {
                text,
                source: kind.to_string(),
                at: version.taken_at,
            });
        }
    }
    None
}

/// Models that can run a configuration, best first for a tie.
fn simulated_models() -> Vec<ModelInfo> {
    catalog()
        .into_iter()
        .filter(|info| info.cli == CliKind::Ios)
        .collect()
}

/// The ports of a device: its interfaces without those that only the
/// configuration makes (a VLAN interface, a loopback, `Gi0/0.10`).
fn ports(interfaces: &[Interface]) -> Vec<String> {
    interfaces
        .iter()
        .map(|interface| interface.name.clone())
        .filter(|name| !is_virtual(name) && !compare::is_sub_interface(name))
        .collect()
}

fn has_port(info: &ModelInfo, name: &str) -> bool {
    info.interfaces.iter().any(|port| ifname::same(port, name))
}

/// The model whose ports cover most of the device's real ports.
fn choose_model(interfaces: &[Interface]) -> (ModelInfo, Vec<String>, Vec<String>) {
    let physical = ports(interfaces);
    let models = simulated_models();
    let score = |info: &ModelInfo| physical.iter().filter(|name| has_port(info, name)).count();
    // The catalog is in palette order, so on a tie the plainest model wins
    // (a router before a firewall, an access switch before a layer-3 one).
    let mut best: Option<&ModelInfo> = None;
    for info in &models {
        let better = match best {
            None => true,
            Some(current) => {
                let (theirs, ours) = (score(current), score(info));
                ours > theirs
                    || (ours == theirs && info.interfaces.len() < current.interfaces.len())
            }
        };
        if better {
            best = Some(info);
        }
    }
    let best = best.cloned().unwrap_or_else(|| models[0].clone());
    let (mapped, unmapped): (Vec<String>, Vec<String>) =
        physical.into_iter().partition(|name| has_port(&best, name));
    (best, mapped, unmapped)
}

/// A node name the simulator accepts, unique in the lab.
fn node_name(source: &Source, taken: &mut BTreeSet<String>) -> String {
    let raw = source
        .facts
        .as_ref()
        .map(|facts| facts.hostname.clone())
        .filter(|hostname| !hostname.is_empty())
        .unwrap_or_else(|| source.device.name.clone());
    let raw = raw.split('.').next().unwrap_or(&raw).to_string();
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .take(63)
        .collect();
    let base = if cleaned.is_empty() {
        "device".to_string()
    } else {
        cleaned
    };
    let mut name = base.clone();
    let mut n = 2;
    while taken.contains(&name.to_lowercase()) {
        name = format!("{base}-{n}");
        n += 1;
    }
    taken.insert(name.to_lowercase());
    name
}

/// Does this neighbour row point at another device in the twin?
fn match_node(neighbor: &Neighbor, names: &BTreeMap<String, String>) -> Option<String> {
    let device = neighbor
        .device
        .split('.')
        .next()
        .unwrap_or(&neighbor.device);
    names.get(&device.to_lowercase()).cloned()
}

/// A device and the node it becomes.
struct Planned {
    node: String,
    source: Source,
    model: ModelInfo,
    mapped: Vec<String>,
    unmapped: Vec<String>,
}

/// What of the device is not in its copy, besides the refused lines.
fn missing(planned: &Planned, copy: &[nocturne_netsim::VlanRow], alone: bool) -> Vec<String> {
    let mut missing = match &planned.source.vlans {
        None => Vec::new(),
        Some(Ok(vlans)) => vlans::missing(vlans, copy),
        Some(Err(why)) => vec![format!("its VLANs are not known: {why}")],
    };
    if let Err(why) = &planned.source.neighbors
        && !alone
    {
        missing.push(format!("its cables are not known: {why}"));
    }
    match planned.unmapped.as_slice() {
        [] => {}
        [port] => missing.push(format!("the simulated model has no port {port}")),
        ports => missing.push(format!(
            "the simulated model has no ports {}",
            words::list(ports)
        )),
    }
    missing
}

/// Cisco IOS begins a comment with one of these, RouterOS with the other.
fn is_comment(line: &str) -> bool {
    line.trim_start().starts_with(['!', '#'])
}

/// The lab, and what became of each device. The lab holds the devices'
/// configurations as they are; what is said about them goes through
/// `redaction`, because it is kept in the job record and shown to people.
fn build(
    sources: Vec<Source>,
    name: &str,
    redaction: &Redaction,
) -> AppResult<(LabRecord, Vec<TwinNode>, Vec<TwinLink>)> {
    let mut taken = BTreeSet::new();
    let plan: Vec<Planned> = sources
        .into_iter()
        .map(|source| {
            let node = node_name(&source, &mut taken);
            let (model, mapped, unmapped) = choose_model(&source.interfaces);
            Planned {
                node,
                source,
                model,
                mapped,
                unmapped,
            }
        })
        .collect();

    // Every name a neighbour row could use for one of our nodes.
    let mut aliases: BTreeMap<String, String> = BTreeMap::new();
    for Planned { node, source, .. } in &plan {
        aliases.insert(node.to_lowercase(), node.clone());
        aliases.insert(source.device.name.to_lowercase(), node.clone());
        if let Some(facts) = &source.facts
            && !facts.hostname.is_empty()
        {
            let short = facts
                .hostname
                .split('.')
                .next()
                .unwrap_or(&facts.hostname)
                .to_lowercase();
            aliases.insert(short, node.clone());
        }
    }

    let nodes: Vec<NodeSpec> = plan
        .iter()
        .enumerate()
        .map(|(index, planned)| NodeSpec {
            name: planned.node.clone(),
            model: planned.model.id.clone(),
            x: 180.0 + (index % 4) as f32 * 240.0,
            y: 160.0 + (index / 4) as f32 * 200.0,
            startup_config: Some(planned.source.config.text.clone()),
            vlan_dat: match &planned.source.vlans {
                Some(Ok(vlans)) => vlans::database(vlans),
                _ => None,
            },
            ..NodeSpec::default()
        })
        .collect();
    let links = links(&plan, &aliases);

    let spec = LabSpec {
        name: name.to_string(),
        description: format!(
            "A copy of {} of the real network.",
            words::count(plan.len(), "device", "devices")
        ),
        nodes,
        links: links
            .iter()
            .map(|link| LinkSpec {
                a: Endpoint {
                    node: link.a.clone(),
                    interface: link.a_interface.clone(),
                },
                b: Endpoint {
                    node: link.b.clone(),
                    interface: link.b_interface.clone(),
                },
                cable: CableKind::Auto,
            })
            .collect(),
        ..LabSpec::default()
    };

    // Boot it once to find out what the simulator made of each device.
    let sim = Lab::from_spec(&spec).map_err(model::sim_error)?;
    let alone = plan.len() == 1;
    let made_at = now_ms();
    let mut record = LabRecord::new(spec);
    let mut report = Vec::new();
    for planned in plan {
        let id = sim
            .node_by_name(&planned.node)
            .ok_or_else(|| AppError::internal("the simulator lost a device"))?;
        let copied = sim.node_tables(id).map_err(model::sim_error)?;
        let mut missing = missing(&planned, &copied.vlans, alone);
        let Planned {
            node,
            source,
            model,
            mapped,
            unmapped,
        } = planned;
        let refused: Vec<(String, String)> = sim
            .startup_errors(id)
            .into_iter()
            .filter(|(line, _)| !is_comment(line))
            .map(|(line, error)| (line, error.trim().to_string()))
            .collect();
        let rejected = redaction.refused(&source.config.text, refused);
        let config_lines = source
            .config
            .text
            .lines()
            .filter(|line| !line.trim().is_empty() && !is_comment(line))
            .count();
        let accepted = config_lines.saturating_sub(rejected.len());
        if config_lines > 0 && accepted == 0 {
            missing.insert(
                0,
                "its configuration, of which the simulator, speaking Cisco IOS, understands no line"
                    .into(),
            );
        }
        record.copies.insert(
            node.clone(),
            CopyOf {
                device_id: source.device.id.clone(),
                device: source.device.name.clone(),
                made_at,
                config_lines,
                accepted,
                missing: missing.clone(),
                opened: Vec::new(),
            },
        );
        if let Some(profile) = source.profile
            && !record.source_profiles.contains(&profile)
        {
            record.source_profiles.push(profile);
        }
        report.push(TwinNode {
            device_id: source.device.id,
            device: source.device.name,
            node,
            model: model.id,
            model_label: model.label,
            config_source: source.config.source,
            config_at: source.config.at,
            read_at: source.read_at,
            config_lines,
            accepted,
            rejected,
            missing,
            interfaces_mapped: mapped,
            interfaces_unmapped: unmapped,
            copy: None,
        });
    }
    Ok((record, report, links))
}

/// The cables between the copies, from what each device said of its
/// neighbours. An interface takes one cable: the first row that names it wins.
fn links(plan: &[Planned], aliases: &BTreeMap<String, String>) -> Vec<TwinLink> {
    let mut links: Vec<TwinLink> = Vec::new();
    let mut cabled: BTreeSet<String> = BTreeSet::new();
    for near in plan {
        for neighbor in near.source.neighbors.iter().flatten() {
            let Some(far) = match_node(neighbor, aliases)
                .filter(|other| *other != near.node)
                .and_then(|other| plan.iter().find(|planned| planned.node == other))
            else {
                continue;
            };
            let local = ifname::long(&neighbor.local_interface);
            let remote = ifname::long(&neighbor.remote_interface);
            if !has_port(&near.model, &local) || !has_port(&far.model, &remote) {
                continue;
            }
            let ends = [
                format!("{}:{local}", near.node).to_lowercase(),
                format!("{}:{remote}", far.node).to_lowercase(),
            ];
            if ends.iter().any(|end| cabled.contains(end)) {
                continue;
            }
            cabled.extend(ends);
            links.push(TwinLink {
                a: near.node.clone(),
                a_interface: local,
                b: far.node.clone(),
                b_interface: remote,
                protocol: neighbor.protocol.clone(),
            });
        }
    }
    links
}

// ------------------------------------------------------------------- the job

/// Read and back up what is missing of the devices, as the first two steps.
async fn prepare(ctx: &JobCtx, devices: &[Device]) -> AppResult<Vec<Attempt>> {
    let app = ctx.app();
    let mut attempts: Vec<Attempt> = devices.iter().map(|_| Attempt::default()).collect();
    // A simulated device is refused anyway.
    let real = |device: &Device| device.lab.is_none();

    let mut reading = Vec::new();
    for (at, device) in devices.iter().enumerate().filter(|(_, d)| real(d)) {
        let kinds = unread(app, &device.id)?;
        if !kinds.is_empty() {
            reading.push((at, device.clone(), kinds));
        }
    }
    let asked = reading.len();
    let told = |done: usize, total: usize| {
        ctx.progress(READ, format!("Reading the devices: {done} of {total}"));
    };
    let read = ready::each(ctx, reading, told, |app, (at, device, kinds)| async move {
        (at, read_source(&app, &device, &kinds).await)
    })
    .await?;
    let mut answered = 0;
    for (at, outcome) in read {
        let device = &devices[at];
        answered += usize::from(outcome.is_ok());
        match outcome {
            Ok(problems) => attempts[at].problems = problems,
            Err(why) => {
                ctx.device(
                    &device.id,
                    "warn",
                    format!("{} could not be read: {why}", device.name),
                );
                attempts[at].unreachable = Some(why);
            }
        }
    }
    if asked == 0 && devices.iter().any(real) {
        ctx.info("The devices had been read before");
    } else if answered > 0 {
        ctx.info(format!(
            "Read {}",
            words::count(answered, "device", "devices")
        ));
    }

    let without: Vec<usize> = devices
        .iter()
        .enumerate()
        .filter(|(_, device)| real(device) && latest_config(app, &device.id).is_none())
        // Nothing can be made of a device whose interfaces nobody knows, and
        // one that did not answer a moment ago does not answer now.
        .filter(|(at, _)| attempts[*at].unreachable.is_none())
        .map(|(at, _)| at)
        .collect();
    let any =
        |(device, attempt): (&Device, &Attempt)| real(device) && attempt.unreachable.is_none();
    if devices.iter().zip(&attempts).any(any) {
        ctx.progress(BACK_UP, "Backing up the devices");
    }
    let ids: Vec<String> = without.iter().map(|at| devices[*at].id.clone()).collect();
    let failed = ready::back_up(ctx, &ids).await?;
    for &at in &without {
        attempts[at].not_backed_up = match &failed {
            None => Some("this build of Nocturne makes no backups".into()),
            Some(failed) => failed.get(&devices[at].id).cloned(),
        };
    }
    for attempt in &mut attempts {
        if attempt.not_backed_up.is_none() {
            attempt.not_backed_up = attempt.unreachable.clone();
        }
    }
    let backed_up = without
        .iter()
        .filter(|at| attempts[**at].not_backed_up.is_none())
        .count();
    if backed_up > 0 {
        ctx.info(format!(
            "Backed up {}",
            words::count(backed_up, "device", "devices")
        ));
    } else if without.is_empty() && devices.iter().zip(&attempts).any(any) {
        ctx.info("The devices had a backup already");
    }
    Ok(attempts)
}

/// Log in to the copies, read them, back them up and hold each beside its
/// device: the last three steps, on a lab that has just been started.
async fn try_copies(ctx: &JobCtx, lab_id: &str, nodes: &mut [TwinNode]) -> AppResult<()> {
    let app = ctx.app();
    let record = model::load(app, lab_id)?;
    let copies: Vec<Target> = ready::targets(app, &record)?;
    let ids: Vec<String> = copies.iter().map(|copy| copy.device_id.clone()).collect();
    let readings = ready::read(ctx, lab_id, copies, |done, total| {
        ctx.progress(
            READ_COPIES,
            format!("Logging in to the copies and reading them: {done} of {total}"),
        );
    })
    .await?;
    for reading in &readings {
        ready::tell(ctx, reading);
    }
    ready::remember_opened(app, lab_id, &readings)?;

    ctx.progress(BACK_UP_COPIES, "Backing up the copies");
    let failed = ready::back_up(ctx, &ids).await?;
    // They have been read: no start has to do it again.
    runtime::change_record(app, lab_id, |record| {
        record.first_read = false;
        Ok(())
    })?;

    ctx.progress(COMPARE, "Comparing each copy with its device");
    let beside = compare::Beside::read(app, lab_id)?;
    for reading in readings {
        let Some(node) = nodes.iter_mut().find(|node| node.node == reading.node) else {
            continue;
        };
        let tables = beside
            .compare(app, &node.node)?
            .tables
            .into_iter()
            .map(|table| TwinTable {
                kind: table.kind,
                command: table.command,
                known: table.device_at.is_some() && table.copy_at.is_some(),
                counts: table.counts,
            })
            .collect();
        let not_backed_up = match &failed {
            None => Some("this build of Nocturne makes no backups".to_string()),
            Some(failed) => failed.get(&reading.device_id).cloned(),
        };
        if let Some(why) = &not_backed_up {
            ctx.device(
                &reading.device_id,
                "warn",
                format!("{} was not backed up: {why}", node.node),
            );
        }
        node.copy = Some(TwinCopy {
            reading,
            not_backed_up,
            tables,
        });
    }
    Ok(())
}

async fn twin(ctx: JobCtx, devices: Vec<Device>, wanted_name: Option<String>) -> AppResult<Value> {
    let app = ctx.app().clone();
    let attempts = prepare(&ctx, &devices).await?;

    let mut sources = Vec::new();
    let mut refused = Vec::new();
    for (device, attempt) in devices.into_iter().zip(&attempts) {
        let source = if device.lab.is_some() {
            Err(refusal(&device, SIMULATED.into()))
        } else {
            // It may have been deleted while the others were read.
            inventory::get(&app, &device.id)
                .map_err(|err| refusal(&device, err.message))
                .and_then(|device| gather(&app, device, attempt))
        };
        match source {
            Ok(source) => sources.push(source),
            Err(refusal) => {
                ctx.device(
                    &refusal.device_id,
                    "warn",
                    format!("{} was not copied: {}", refusal.device, refusal.reason),
                );
                refused.push(refusal);
            }
        }
    }
    if sources.is_empty() {
        let message = match refused.as_slice() {
            [only] => format!("{} could not be copied: {}", only.device, only.reason),
            all => format!("none of the {} devices could be copied", all.len()),
        };
        return Err(AppError::invalid(message).with_details(json!({"refused": refused})));
    }

    // Only now: a job with nothing to build ends at the step that found nothing.
    ctx.progress(BUILD, "Building the lab");
    let name = model::unique_name(&app, wanted_name.as_deref().unwrap_or("Twin"))?;
    // One redaction for the whole result, so that a placeholder is the same
    // value on every node it appears on.
    let mut profiles: Vec<String> = Vec::new();
    for profile in sources.iter().filter_map(|source| source.profile.clone()) {
        if !profiles.contains(&profile) {
            profiles.push(profile);
        }
    }
    let redaction = Redaction::for_lab(&app, &profiles);
    let logins: BTreeMap<String, String> = sources
        .iter()
        .filter_map(|source| {
            Some((
                source.device.id.clone(),
                source.device.credential_id.clone()?,
            ))
        })
        .collect();
    let (mut record, mut nodes, links) = build(sources, &name, &redaction)?;
    // Until this job has read them itself: it can be cancelled, and the lab
    // may have to be started by hand later.
    record.first_read = true;
    // A copy has its device's configuration, and so asks for its login.
    let credentials = nodes
        .iter()
        .filter_map(|node| Some((node.node.clone(), logins.get(&node.device_id)?.clone())))
        .collect();
    let done = format!(
        "Built lab `{name}` as a copy of {}",
        words::count(nodes.len(), "device", "devices")
    );
    ctx.check()?;
    let lab_id = record.id.clone();
    api::insert_record(&app, record, &credentials, "labs.twin", done)?;
    for node in &nodes {
        let whole = node.rejected.is_empty() && node.missing.is_empty();
        ctx.device(
            &node.device_id,
            if whole { "info" } else { "warn" },
            format!(
                "{} is {} in the lab, a {}: {} of {} lines{}",
                node.device,
                node.node,
                node.model_label,
                node.accepted,
                node.config_lines,
                if node.missing.is_empty() {
                    String::new()
                } else {
                    format!(", but {}", node.missing.join("; "))
                }
            ),
        );
    }

    ctx.progress(START, "Starting the lab");
    // The devices of a lab that starts settle before it answers; a large one
    // takes a while, and whoever does not want it any more need not wait.
    let started = ctx
        .race(async { Ok(runtime::bring_up(&app, &lab_id).await) })
        .await?;
    let not_started = match started {
        Ok((lab, _)) => {
            let work = try_copies(&ctx, &lab_id, &mut nodes);
            ready::while_running(&ctx, &lab, work).await?;
            None
        }
        Err(err) => {
            ctx.warn(format!(
                "The lab was built and not started: {}",
                err.message
            ));
            Some(err.message)
        }
    };
    ctx.progress(STEPS, "Done");
    Ok(json!({
        "lab_id": lab_id,
        "name": name,
        "nodes": nodes,
        "links": links,
        "refused": refused,
        // Why the copies were not tried out; they will be read and backed up
        // when the lab is started by hand.
        "not_started": not_started,
    }))
}

/// The devices somebody named, each once.
fn chosen(app: &App, references: &[String]) -> AppResult<Vec<Device>> {
    let mut devices: Vec<Device> = Vec::new();
    for reference in references {
        let device = inventory::find(app, reference)?;
        if !devices.iter().any(|known| known.id == device.id) {
            devices.push(device);
        }
    }
    Ok(devices)
}

pub fn init(router: &mut Router) {
    router.add(
        "labs.twin.preview",
        |app: App, params: TwinParams| async move {
            chosen(&app, &params.device_ids)?
                .iter()
                .map(|device| forecast(&app, device))
                .collect::<AppResult<Vec<Forecast>>>()
        },
    );
    router.add("labs.twin", |app: App, params: TwinParams| async move {
        if params.device_ids.is_empty() {
            return Err(AppError::invalid("choose at least one device to copy"));
        }
        let devices = chosen(&app, &params.device_ids)?;
        let ids: Vec<String> = devices.iter().map(|device| device.id.clone()).collect();
        let title = match devices.as_slice() {
            [only] => format!("Copy {} into a lab", only.name),
            all => format!("Copy {} devices into a lab", all.len()),
        };
        let spec = JobSpec::new("labs.twin", title).devices(&ids).total(STEPS);
        let job = jobs::start(&app, spec, move |ctx| twin(ctx, devices, params.name));
        Ok(jobs::started(&job))
    });
}
