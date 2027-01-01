//! Reading a device's tables over SNMP.
//!
//! The same questions a profile answers from a command line — which MAC
//! address is on which port, which address has which MAC — asked of the
//! standard MIBs, which any managed device serves whoever made it. The rows
//! have the same shape and go into the same documents ([`crate::collect`]),
//! so nothing that reads them knows the difference, beyond a `source` that
//! says `snmp`.
//!
//! What the reader is careful about:
//!
//! * **A table is whole or it was not read.** A walk ends because the agent
//!   says so. One that was cut short by the agent, by a limit or by the
//!   clock looks exactly like a small table, so it is a failure with its
//!   reason and no rows ([`ask`]).
//! * **Rows are tied to interfaces by what the agent says now.** An ifIndex
//!   means nothing after the device restarts, and a bridge port is not an
//!   interface. Every read takes the interface table with it, throws
//!   everything away if the device restarted in between, and leaves out — and
//!   says that it leaves out — what it cannot tie ([`bridge`],
//!   [`interfaces`]).
//! * **One question at a time.** All requests of the application to one
//!   agent go through its one session ([`session`]); a long table gives it
//!   back after every page, so a poll does not wait for thirty thousand
//!   addresses.

mod addresses;
mod arp;
mod ask;
mod bridge;
mod details;
mod entities;
pub mod interfaces;
mod neighbors;
mod poe;
mod routes;
pub mod session;
mod text;
mod vlans;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use nocturne_drivers::collect::{Problem, ProblemCode, Snapshot};
use nocturne_drivers::detect::{self, GENERIC};
use nocturne_drivers::model::Kind;
use nocturne_drivers::profile::{Platform, SnmpSpec};
use nocturne_snmp::{Value, oids};
use tokio::time::Instant;

use ask::{Agent, Asked, Trouble};
use bridge::Ports;
use entities::{Make, Part};
use interfaces::Interfaces;
use vlans::Vlans;

use crate::app::App;
use crate::error::{AppError, AppResult};
use crate::model::Device;
use crate::util::now_ms;
use crate::{inventory, profiles};
pub use session::{SnmpState, waits_for_the_vault};

/// The kinds an agent can be asked for, in the order it is asked.
pub const KINDS: [Kind; 10] = [
    Kind::MacTable,
    Kind::Arp,
    Kind::Interfaces,
    Kind::Neighbors,
    Kind::Poe,
    Kind::PoeBudget,
    Kind::Vlans,
    Kind::Facts,
    Kind::Inventory,
    Kind::Routes,
];

/// What an agent answered: the rows, or that it has no such table — which is
/// not the same as a table with nothing in it.
type Answer<T> = Asked<Option<T>>;

/// One read of one device.
struct Reader {
    agent: Agent,
    /// What the device's profile knows of its agent.
    spec: SnmpSpec,
    interfaces: Interfaces,
    /// The interface each LLDP port number is announced for, once asked for.
    announced: Option<BTreeMap<u32, u32>>,
    /// What the agent says of its bridge ports, and of its VLANs, once asked
    /// for.
    ports: Option<Asked<Ports>>,
    vlans: Option<Answer<Arc<Vlans>>>,
    /// The make of the device, and what it lists as its parts, once asked
    /// for.
    make: Make,
    parts: Option<Asked<Arc<Vec<Part>>>>,
    /// What is known to be missing from the rows of the kind being read.
    missing: Vec<String>,
}

impl Reader {
    /// Say that the rows are not all there is.
    fn missing(&mut self, what: String) {
        self.missing.push(what);
    }
}

/// What an agent said.
#[derive(Debug, Default)]
pub struct Read {
    pub snapshot: Snapshot,
    /// When the reading of each kind began. A switch may be read for minutes,
    /// and its first table is as old as it is when the last one is in.
    pub began: Vec<(Kind, i64)>,
}

/// Read `kinds` from the device's agent.
///
/// The snapshot says per kind whether it was read, and why not when it was
/// not. An error means that nothing was: the device has no credential for
/// SNMP, or its agent does not answer.
pub async fn read(
    app: &App,
    device: &Device,
    platform: Option<&Platform>,
    kinds: &[Kind],
) -> AppResult<Read> {
    let agent = Agent::of(app, device)?;
    let _turn = app.state::<SnmpState>().turn(&device.id).await;
    let long = interfaces::long_names(app, device);
    // What is said of a device nobody has a profile for: agents of makes
    // unknown share their makers' MIBs with ones that are known.
    let unknown = profiles::registry(app)
        .get(GENERIC)
        .map(|platform| platform.profile.snmp.clone())
        .unwrap_or_default();
    let mut spec =
        platform.map_or_else(|| unknown.clone(), |platform| platform.profile.snmp.clone());
    if spec.poe.is_empty() {
        // One request says which of these an agent has, so a type of device
        // that names none is asked for all that are known.
        spec.poe = unknown.poe;
    }
    read_from(agent, spec, Make::of(platform), long, kinds).await
}

/// Which platform the device's agent says it is, remembered the way what a
/// session finds out is. `None` when it does not answer, or is of a make no
/// profile describes.
pub async fn identify(app: &App, device: &Device) -> AppResult<Option<Arc<Platform>>> {
    let mut agent = Agent::of(app, device)?;
    let Ok([descr, object_id]) = agent.get([oids::SYS_DESCR, oids::SYS_OBJECT_ID]).await else {
        return Ok(None);
    };
    recognise(app, device, descr.as_ref(), object_id.as_ref())
}

/// [`identify`], for who has asked the agent for its `sysDescr` and its
/// `sysObjectID` already.
pub fn recognise(
    app: &App,
    device: &Device,
    descr: Option<&Value>,
    object_id: Option<&Value>,
) -> AppResult<Option<Arc<Platform>>> {
    let registry = profiles::registry(app);
    let Some(detection) = detect::from_snmp(
        &registry,
        &descr.and_then(Value::as_text).unwrap_or_default(),
        &object_id
            .and_then(Value::as_oid)
            .map(ToString::to_string)
            .unwrap_or_default(),
    ) else {
        return Ok(None);
    };
    let found = detection.profile_id.clone();
    inventory::update_state(app, &device.id, |state| {
        state.detected_profile = Some(found);
    })?;
    Ok(registry.get(&detection.profile_id))
}

async fn read_from(
    mut agent: Agent,
    spec: SnmpSpec,
    make: Make,
    long: bool,
    kinds: &[Kind],
) -> AppResult<Read> {
    // The device may have been somebody else's until now, and that time is
    // not the agent's.
    agent.begin(Kind::Interfaces);
    let started = Instant::now();
    let [before] = agent
        .get([oids::SYS_UP_TIME])
        .await
        .map_err(|trouble| match trouble {
            // All there is to go by: an agent does not say that it was asked
            // with the wrong community, it says nothing.
            Trouble::Silent(message) => AppError::timeout(format!(
                "{message}. Check that SNMP is switched on there and lets this computer ask, and that the community or the user in its credential is right"
            )),
            Trouble::Bad(message) => AppError::unavailable(message),
        })?;
    let kinds: Vec<Kind> = KINDS
        .into_iter()
        .filter(|kind| kinds.contains(kind))
        .collect();
    let mut snapshot = Snapshot::default();
    let mut began = Vec::with_capacity(kinds.len());

    let interfaces = Interfaces::read(&mut agent, long).await;
    let mut reader = Reader {
        agent,
        spec,
        interfaces: Interfaces::default(),
        announced: None,
        ports: None,
        vlans: None,
        make,
        parts: None,
        missing: Vec::new(),
    };
    // Why nothing more is asked: the agent has stopped answering. And why
    // nothing that is read by the interface table is, when that could not be.
    let (mut over, mut unusable) = (None, None);
    match interfaces {
        Ok(interfaces) => reader.interfaces = interfaces,
        Err(Trouble::Silent(reason)) => over = Some(reason),
        Err(Trouble::Bad(reason)) => unusable = Some(reason),
    }
    for kind in kinds {
        let without = unusable
            .as_ref()
            .filter(|_| !matches!(kind, Kind::Facts | Kind::Inventory));
        if let Some(reason) = over.as_ref().or(without) {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Failed,
                message: reason.clone(),
            });
            continue;
        }
        reader.agent.begin(kind);
        began.push((kind, now_ms()));
        let mut settle = Settle {
            kind,
            problems: &mut snapshot.problems,
            over: &mut over,
        };
        match kind {
            Kind::MacTable => {
                let answer = reader.mac_table().await;
                snapshot.mac_table = settle.answer(answer, &mut reader.missing);
            }
            Kind::Arp => {
                let answer = reader.arp().await;
                snapshot.arp = settle.answer(answer, &mut reader.missing);
            }
            Kind::Interfaces => {
                let answer = reader.details().await;
                snapshot.interfaces = settle.answer(answer, &mut reader.missing);
            }
            Kind::Vlans => {
                let answer = reader.vlans().await;
                snapshot.vlans = settle.answer(answer, &mut reader.missing);
            }
            Kind::Neighbors => {
                let answer = reader.neighbors().await;
                snapshot.neighbors = settle.answer(answer, &mut reader.missing);
            }
            Kind::Poe => {
                let answer = reader.poe().await;
                snapshot.poe = settle.answer(answer, &mut reader.missing);
            }
            Kind::PoeBudget => {
                let answer = reader.poe_budget().await;
                snapshot.poe_budget = settle.answer(answer, &mut reader.missing);
            }
            Kind::Facts => {
                let answer = reader.facts().await;
                snapshot.facts = settle
                    .answer(answer, &mut reader.missing)
                    .and_then(|facts| facts.into_iter().next());
            }
            Kind::Inventory => {
                let answer = reader.inventory().await;
                snapshot.inventory = settle.answer(answer, &mut reader.missing);
            }
            Kind::Routes => {
                let answer = reader.routes().await;
                snapshot.routes = settle.answer(answer, &mut reader.missing);
            }
            _ => {}
        }
    }

    // An ifIndex holds until the device restarts, so rows read across a
    // restart may stand under names from before it.
    if let Some(before) = before.as_ref().and_then(ticks)
        && let Ok([Some(after)]) = reader.agent.get([oids::SYS_UP_TIME]).await
        && let Some(after) = ticks(&after)
        && restarted(before, after, started.elapsed())
    {
        discard(&mut snapshot);
    }
    reader.agent.still_wanted().map_err(AppError::conflict)?;
    snapshot.steps = reader.agent.steps;
    Ok(Read { snapshot, began })
}

/// Where the answer about one kind goes.
struct Settle<'a> {
    kind: Kind,
    problems: &'a mut Vec<Problem>,
    over: &'a mut Option<String>,
}

impl Settle<'_> {
    fn answer<T>(&mut self, answer: Answer<T>, missing: &mut Vec<String>) -> Option<T> {
        let missing = std::mem::take(missing);
        let (rows, code, messages) = match answer {
            Ok(Some(rows)) => (Some(rows), ProblemCode::Partial, missing),
            // The reader may know more than that there is no table.
            Ok(None) if !missing.is_empty() => (None, ProblemCode::Unsupported, missing),
            Ok(None) => (
                None,
                ProblemCode::Unsupported,
                vec![unsupported(self.kind).to_string()],
            ),
            Err(trouble) => {
                if let Trouble::Silent(message) = &trouble {
                    *self.over = Some(format!("not asked for, because {message}"));
                }
                (None, ProblemCode::Failed, vec![trouble.to_string()])
            }
        };
        self.problems
            .extend(messages.into_iter().map(|message| Problem {
                kind: self.kind,
                code,
                message,
            }));
        rows
    }
}

/// What it means that an agent has nothing to say about a kind.
fn unsupported(kind: Kind) -> &'static str {
    match kind {
        Kind::MacTable => {
            "the agent has no MAC address table: it serves neither Q-BRIDGE-MIB nor BRIDGE-MIB"
        }
        Kind::Arp => "the agent has no ARP table: it does not serve IP-MIB",
        Kind::Vlans => {
            "the agent has no list of VLANs: it serves neither of the two that Q-BRIDGE-MIB has"
        }
        Kind::Neighbors => {
            "the agent has no table of neighbours: it serves neither LLDP-MIB nor CISCO-CDP-MIB"
        }
        Kind::Poe => {
            "the agent says of no port that it can give power: it serves neither POWER-ETHERNET-MIB nor a table of its maker's that the device's type knows"
        }
        Kind::PoeBudget => {
            "the agent says of no supply for Power over Ethernet what it can give or what is drawn from it"
        }
        Kind::Facts => "the agent says nothing of the device",
        Kind::Inventory => {
            "the agent has no list of the device's parts: it does not serve ENTITY-MIB"
        }
        Kind::Routes => {
            "the agent has no routing table: it serves neither IP-FORWARD-MIB nor the table before it"
        }
        _ => "this is not read over SNMP",
    }
}

/// `sysUpTime`, in hundredths of a second.
fn ticks(value: &Value) -> Option<u32> {
    value.as_u64().and_then(|ticks| u32::try_from(ticks).ok())
}

/// Whether a device whose uptime was `before` and is `after`, `elapsed`
/// later, has restarted in between.
///
/// The counter turns over after 497 days, which is not a restart, and an
/// agent's clock need not be ours: what no clock does is run for months in a
/// few minutes.
fn restarted(before: u32, after: u32, elapsed: Duration) -> bool {
    let ran = u128::from(after.wrapping_sub(before));
    ran > elapsed.as_millis() / 10 * 20 + 6_000
}

/// Keep nothing of a read the device restarted in.
fn discard(snapshot: &mut Snapshot) {
    let read: Vec<Kind> = KINDS
        .into_iter()
        .filter(|kind| snapshot.has(*kind))
        .collect();
    let (problems, steps) = (
        std::mem::take(&mut snapshot.problems),
        std::mem::take(&mut snapshot.steps),
    );
    *snapshot = Snapshot {
        steps,
        problems: problems
            .into_iter()
            .filter(|problem| !read.contains(&problem.kind))
            .collect(),
        ..Snapshot::default()
    };
    snapshot.problems.extend(read.into_iter().map(|kind| Problem {
        kind,
        code: ProblemCode::Failed,
        message: "the device restarted while it was being read, and may have numbered its interfaces afresh, so what was read was not kept".into(),
    }));
}

// What the agent says is compared with what the kernel says, which this
// reads the way Linux tells it.
#[cfg(all(test, target_os = "linux"))]
mod snmpd;
#[cfg(test)]
mod tests;
