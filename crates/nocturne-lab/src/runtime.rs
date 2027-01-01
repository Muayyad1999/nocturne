//! The life a running lab has: a `Lab` in memory, a ticker advancing it, the
//! capture buffer, autosaving and the events that come out of the simulator.
//!
//! Every access to the simulator goes through [`RunningLab::with`], which holds
//! a plain mutex for as long as one synchronous call takes and no longer;
//! nothing in this module awaits while holding it. What takes long on a large
//! lab — loading it and letting it converge, rebooting every node of it — is
//! never done under that mutex nor on the async runtime: it runs on a blocking
//! thread, and a running lab's simulator is taken out of the mutex for as long
//! as it needs ([`RunningLab::away`]). Meanwhile whatever needs the simulator
//! is refused at once, in words that say why, so that no task of the runtime
//! ever waits on a lab that is busy.

use std::collections::{HashMap, VecDeque};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use nocturne_app::store::LogEntry;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use nocturne_netsim::{
    CliKind, ConsoleId, Fault, Lab, LabEvent, LabSnapshot, LabSpec, Light, LinkId, NodeId,
    PacketEvent,
};
use parking_lot::{Mutex, RwLock};
use serde::Serialize;
use serde_json::json;
use tokio::sync::{oneshot, watch};
use tokio_util::sync::CancellationToken;

use crate::model::{self, LabRecord, Settings};
use crate::{devices, ready};

/// How often the settings are re-read by a ticker, in ticks.
const SETTINGS_EVERY: u64 = 40;
/// `labs.tick` is published at most this often.
const TICK_EVENT_MS: i64 = 250;
/// While no light and no rate changes, `labs.tick` still comes about this
/// often, for the clock: a lab nothing happens in is a lab whose time goes on.
const CLOCK_EVENT_MS: i64 = 1_000;
/// `labs.changed` caused by simulator events is published at most this often.
const CHANGED_EVENT_MS: i64 = 250;
/// `labs.packets` batches are published at most this often.
const PACKET_EVENT_MS: i64 = 100;
/// Packet events in one `labs.packets` batch.
const PACKET_BATCH: usize = 500;
/// Simulated time handed to `Lab::settle` at a time: one of the simulator's
/// own settling steps (250 ms). Settled a slice at a time, a lab stops at
/// exactly the instants one long `settle` would and ends in the same state —
/// a pure function of the lab, never of how fast this machine is — and the
/// work can be abandoned between two slices. Only a console open through it
/// notices: it prints the log messages slice by slice, as a device does,
/// rather than all of them at the end.
const SETTLE_SLICE_US: u64 = 250_000;
/// How often a start loads a lab that somebody goes on changing, before it
/// gives up: a large lab takes longer to load than a person takes to draw the
/// next cable, and a start has to end.
const MAX_LOADS: usize = 4;

// --------------------------------------------------------------------- state

#[derive(Default)]
pub struct LabsState {
    labs: Mutex<Labs>,
    /// One lock per lab, held while its record is read, changed and written
    /// back ([`change_record`]).
    records: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

impl LabsState {
    fn record_lock(&self, id: &str) -> Arc<Mutex<()>> {
        Arc::clone(self.records.lock().entry(id.to_string()).or_default())
    }
}

#[derive(Default)]
struct Labs {
    running: HashMap<String, Arc<RunningLab>>,
    /// Labs being loaded, each with the token that ends it. They count against
    /// `max_running` from the moment they start loading, so two starts side by
    /// side cannot both take the last place.
    loading: HashMap<String, CancellationToken>,
    /// One gate per lab, held while that lab is being started: a second start
    /// of the same lab waits for the first and then finds it running, while
    /// starts of different labs never wait for one another.
    gates: HashMap<String, Arc<Gate>>,
}

#[derive(Default)]
struct Gate {
    turn: tokio::sync::Mutex<()>,
    /// How often a start of this lab was stopped. A start that waited behind
    /// one of them was asked for before the stop, and must not do what the
    /// stop has just prevented.
    stopped: AtomicU64,
}

/// What a node's configuration looked like when it last booted, so that
/// "unsaved" means "a restart would lose this".
#[derive(Clone, Copy)]
struct NodeSave {
    startup: u64,
    /// Hash of the running configuration the node had just after booting.
    baseline: u64,
    running: u64,
}

/// A node's running and startup configurations, hashed; `None` for a node
/// that cannot show them (powered off, no command line).
type Measure = (NodeId, Option<(u64, u64)>);

struct Packets {
    events: VecDeque<PacketEvent>,
    capacity: usize,
    /// The sequence number of the latest event seen.
    last_seq: Option<u32>,
    /// The sequence number of the latest event sent in a `labs.packets` event.
    sent_seq: Option<u32>,
    /// Events that had to make room for newer ones since the recording began.
    forgotten: u64,
    /// How the latest traces ended, oldest first. `labs.trace_done` says it
    /// once; whoever was not listening then (a page that was loaded again)
    /// reads it here.
    traces: VecDeque<TraceEnd>,
}

/// How many ended traces a lab remembers.
const TRACES_KEPT: usize = 50;

/// How one traced PDU ended.
#[derive(Clone, Debug, serde::Serialize)]
pub struct TraceEnd {
    pub trace_id: u32,
    pub ok: bool,
    /// The simulator's own sentence.
    pub summary: String,
}

/// What `labs.packets` answers.
#[derive(Debug, serde::Serialize)]
pub struct PacketPage {
    pub events: Vec<PacketEvent>,
    pub next_seq: u32,
    /// How many events are kept at most.
    pub capacity: usize,
    /// How many had to make room for newer ones since the recording began.
    pub forgotten: u64,
    /// Everything that happens is being recorded; without it only traced
    /// packets are.
    pub capture: bool,
    /// How the latest traces ended, oldest first.
    pub traces: Vec<TraceEnd>,
}

/// The lab as it is written down. What was broken on purpose is no part of it
/// and ends with the run, so a device whose power a fault took away is written
/// down as one that is on: otherwise it would stay dark after the next start
/// with nothing left to say why, or to repair.
fn spec_of(lab: &Lab) -> LabSpec {
    let mut spec = lab.to_spec();
    let faults = lab.faults();
    let dark: Vec<NodeId> = faults
        .iter()
        .filter_map(|(_, fault)| match fault {
            Fault::PowerOff { node } => Some(*node),
            _ => None,
        })
        .collect();
    if !dark.is_empty() {
        for node in lab.snapshot().nodes {
            if dark.contains(&node.id)
                && let Some(written) = spec.nodes.iter_mut().find(|n| n.name == node.name)
            {
                written.powered = true;
            }
        }
    }
    spec
}

/// Whether the simulator numbered `seq` after `mark`. Its numbers are a u32
/// that wraps, so "after" means "less than half the number space ahead",
/// which holds for any two events in the buffer (it keeps 200,000 at most).
fn follows(seq: u32, mark: u32) -> bool {
    let ahead = seq.wrapping_sub(mark);
    ahead != 0 && ahead < 1 << 31
}

pub struct RunningLab {
    pub id: String,
    sim: Mutex<Sim>,
    speed: RwLock<f32>,
    capture: AtomicBool,
    packets: Mutex<Packets>,
    /// Node id → inventory device id, for the events that name a node.
    devices: RwLock<HashMap<NodeId, String>>,
    saves: Mutex<HashMap<NodeId, NodeSave>>,
    /// Nodes whose saved state should be looked at again on the next tick
    /// (somebody typed on their console, and may have typed `write memory`).
    measure: Mutex<Vec<NodeId>>,
    /// One token per open console, so the consoles of a node that is removed
    /// can be closed with it.
    consoles: Mutex<Vec<(NodeId, CancellationToken)>>,
    dirty: AtomicBool,
    /// Bumped at the end of every tick, and when the simulator comes back
    /// from a reset: consoles wake up and drain their output.
    wake: watch::Sender<u64>,
    /// What open consoles are told when `cancel` fires.
    closing: RwLock<String>,
    /// Cancelled when the lab is stopped or deleted, and when the app shuts down.
    pub cancel: CancellationToken,
}

/// Where a running lab's simulator is.
enum Sim {
    Here(Lab),
    /// On a blocking thread, for work that takes long ([`RunningLab::away`]).
    Away(Away),
}

struct Away {
    /// What a caller that needs the simulator is told meanwhile.
    refusal: String,
    /// The lab as a specification at the moment it went. A reset, the work
    /// that takes it away, reboots every node from exactly this and changes
    /// nothing in it, so this is what a stop writes back and what an export
    /// shows meanwhile.
    spec: LabSpec,
    /// Consoles that closed meanwhile, closed in the simulator when it is back.
    closed: Vec<ConsoleId>,
}

impl RunningLab {
    fn new(id: String, lab: Lab, settings: &Settings, cancel: CancellationToken) -> RunningLab {
        let (wake, _) = watch::channel(0);
        RunningLab {
            id,
            sim: Mutex::new(Sim::Here(lab)),
            speed: RwLock::new(settings.default_speed.clamp(0.0, 16.0)),
            capture: AtomicBool::new(false),
            packets: Mutex::new(Packets {
                events: VecDeque::new(),
                capacity: settings.capture_events.clamp(100, 200_000) as usize,
                last_seq: None,
                sent_seq: None,
                forgotten: 0,
                traces: VecDeque::new(),
            }),
            devices: RwLock::new(HashMap::new()),
            saves: Mutex::new(HashMap::new()),
            measure: Mutex::new(Vec::new()),
            consoles: Mutex::new(Vec::new()),
            dirty: AtomicBool::new(false),
            wake,
            closing: RwLock::new("the lab was stopped".to_string()),
            cancel,
        }
    }

    /// Run `f` against the simulator. Keep it short: the ticker, every
    /// console of the lab and every other caller wait for it. While the
    /// simulator is away (a reset) this refuses at once, saying why, rather
    /// than wait.
    pub fn with<T>(&self, f: impl FnOnce(&mut Lab) -> T) -> AppResult<T> {
        match &mut *self.sim.lock() {
            Sim::Here(lab) => Ok(f(lab)),
            Sim::Away(away) => Err(AppError::unavailable(away.refusal.clone())),
        }
    }

    /// [`RunningLab::with`] for work that can fail itself.
    pub fn try_with<T>(&self, f: impl FnOnce(&mut Lab) -> AppResult<T>) -> AppResult<T> {
        self.with(f)?
    }

    /// Do `work` on the simulator on a blocking thread, however long it takes,
    /// and put the simulator back when it is done. Meanwhile nothing waits for
    /// it: whatever needs it is refused with `refusal`, the ticker skips its
    /// ticks, and the consoles hold their input until it is back. `work` is
    /// handed the lab's token, which fires when the lab is stopped or deleted
    /// or the application shuts down, so that it can give up.
    ///
    /// The simulator is put back by the blocking thread itself, so it comes
    /// back even if the caller stops waiting (a client that went away).
    pub async fn away<T: Send + 'static>(
        self: &Arc<Self>,
        refusal: String,
        work: impl FnOnce(&mut Lab, &CancellationToken) -> T + Send + 'static,
    ) -> AppResult<T> {
        let mut lab = {
            let mut sim = self.sim.lock();
            let going = Sim::Away(Away {
                refusal,
                spec: LabSpec::default(),
                closed: Vec::new(),
            });
            match std::mem::replace(&mut *sim, going) {
                Sim::Here(lab) => {
                    if let Sim::Away(away) = &mut *sim {
                        away.spec = spec_of(&lab);
                    }
                    lab
                }
                Sim::Away(already) => {
                    let refused = AppError::unavailable(already.refusal.clone());
                    *sim = Sim::Away(already);
                    return Err(refused);
                }
            }
        };
        let me = Arc::clone(self);
        let cancel = self.cancel.clone();
        let (done, outcome) = oneshot::channel();
        tokio::task::spawn_blocking(move || {
            // A failing simulator must not take the lab with it: it is put
            // back as the failure left it, as it would have been had the work
            // been done in place.
            let result = std::panic::catch_unwind(AssertUnwindSafe(|| work(&mut lab, &cancel)));
            me.put_back(lab);
            let _ = done.send(result);
        });
        match outcome.await {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Err(AppError::internal(
                "the simulator failed part way; the lab is as the failure left it",
            )),
            Err(_) => Err(AppError::unavailable("the application is shutting down")),
        }
    }

    fn put_back(&self, mut lab: Lab) {
        {
            let mut sim = self.sim.lock();
            if let Sim::Away(away) = &mut *sim {
                for console in away.closed.drain(..) {
                    lab.console_close(console);
                }
            }
            *sim = Sim::Here(lab);
        }
        // The consoles held their input for this.
        self.wake.send_modify(|seen| *seen = seen.wrapping_add(1));
    }

    /// The lab as a specification: from the simulator, or while a reset has
    /// it, as it was when the reset began (which is what the reset restores).
    pub fn spec(&self) -> LabSpec {
        match &*self.sim.lock() {
            Sim::Here(lab) => spec_of(lab),
            Sim::Away(away) => away.spec.clone(),
        }
    }

    pub fn speed(&self) -> f32 {
        *self.speed.read()
    }

    pub fn set_speed(&self, speed: f32) {
        *self.speed.write() = speed;
    }

    pub fn capture(&self) -> bool {
        self.capture.load(Ordering::Relaxed)
    }

    /// Record everything that happens, or stop and forget what was recorded.
    /// `true` when that is a change.
    pub fn set_capture(&self, on: bool) -> AppResult<bool> {
        self.with(|lab| lab.set_capture(on))?;
        let was = self.capture.swap(on, Ordering::Relaxed);
        if !on {
            let mut buffer = self.packets.lock();
            buffer.events.clear();
            buffer.forgotten = 0;
        }
        Ok(was != on)
    }

    /// The lab's specification has changed and should be written back.
    pub fn touch(&self) {
        self.dirty.store(true, Ordering::Relaxed);
    }

    pub fn wake(&self) -> watch::Receiver<u64> {
        self.wake.subscribe()
    }

    /// A console was opened on `node`: the token is cancelled when the lab
    /// stops or when that node is removed.
    pub fn register_console(&self, node: NodeId) -> CancellationToken {
        let token = self.cancel.child_token();
        let mut consoles = self.consoles.lock();
        consoles.retain(|(_, open)| !open.is_cancelled());
        consoles.push((node, token.clone()));
        token
    }

    /// Close a console in the simulator: now, or if a reset has the
    /// simulator, as soon as it is back.
    pub fn close_console(&self, console: ConsoleId) {
        match &mut *self.sim.lock() {
            Sim::Here(lab) => lab.console_close(console),
            Sim::Away(away) => away.closed.push(console),
        }
    }

    /// Close the consoles open on a node (it is about to disappear).
    pub fn close_consoles_of(&self, node: NodeId) {
        self.consoles.lock().retain(|(open_on, token)| {
            if *open_on == node {
                token.cancel();
                false
            } else {
                true
            }
        });
    }

    /// Stop the ticker and close the consoles, saying why.
    pub fn close(&self, reason: &str) {
        *self.closing.write() = reason.to_string();
        self.cancel.cancel();
    }

    pub fn closing_reason(&self) -> String {
        self.closing.read().clone()
    }

    /// Keep packet events that came out of the simulator for the inspector.
    fn record_packets(&self, events: Vec<PacketEvent>) {
        let Some(last) = events.last().map(|event| event.seq) else {
            return;
        };
        let mut buffer = self.packets.lock();
        buffer.events.extend(events);
        buffer.last_seq = Some(last);
        let excess = buffer.events.len().saturating_sub(buffer.capacity);
        buffer.events.drain(..excess);
        buffer.forgotten += excess as u64;
    }

    fn record_trace(&self, end: TraceEnd) {
        let mut buffer = self.packets.lock();
        if buffer.traces.len() >= TRACES_KEPT {
            buffer.traces.pop_front();
        }
        buffer.traces.push_back(end);
    }

    /// Packet events after `after_seq` (every one kept, without it), oldest
    /// first, and what to pass as `after_seq` next time: the last one's
    /// sequence number or, when there is nothing newer, the one asked after.
    pub fn packets(&self, after_seq: Option<u32>, limit: usize) -> PacketPage {
        let buffer = self.packets.lock();
        let events: Vec<PacketEvent> = buffer
            .events
            .iter()
            .filter(|event| after_seq.is_none_or(|mark| follows(event.seq, mark)))
            .take(limit)
            .cloned()
            .collect();
        let next = events
            .last()
            .map(|event| event.seq)
            .or(after_seq)
            .or(buffer.last_seq)
            .unwrap_or(0);
        PacketPage {
            events,
            next_seq: next,
            capacity: buffer.capacity,
            forgotten: buffer.forgotten,
            capture: self.capture(),
            traces: buffer.traces.iter().cloned().collect(),
        }
    }

    /// Nodes whose running configuration a restart would lose.
    pub fn unsaved_nodes(&self) -> AppResult<Vec<String>> {
        let saves = self.saves.lock().clone();
        let mut names: Vec<String> = self.with(|lab| {
            lab.snapshot()
                .nodes
                .into_iter()
                .filter(|node| {
                    saves
                        .get(&node.id)
                        .is_some_and(|save| save.running != save.baseline)
                })
                .map(|node| node.name)
                .collect()
        })?;
        names.sort();
        Ok(names)
    }

    /// Look at this node's saved state again on the next tick.
    pub fn measure(&self, node: NodeId) {
        let mut pending = self.measure.lock();
        if !pending.contains(&node) {
            pending.push(node);
        }
    }

    /// Forget what a node's configuration looked like: it has just rebooted,
    /// so the next look re-takes the baseline.
    pub fn forget_baseline(&self, node: NodeId) {
        self.saves.lock().remove(&node);
        self.refresh_saves(&[node]);
    }

    fn refresh_saves(&self, nodes: &[NodeId]) {
        // While a reset has the simulator there is nothing to look at, and the
        // reset takes every baseline again when it is done.
        if let Ok(measured) = self.with(|lab| measure_configs(lab, nodes)) {
            store_measures(&mut self.saves.lock(), measured);
        }
    }

    /// Take every node's baseline again, from what each showed just after
    /// all of them booted (a load or a reset).
    fn rebaseline(&self, measured: Vec<Measure>) {
        let mut saves = self.saves.lock();
        saves.clear();
        store_measures(&mut saves, measured);
    }
}

fn store_measures(saves: &mut HashMap<NodeId, NodeSave>, measured: Vec<Measure>) {
    for (node, measure) in measured {
        let Some((running, startup)) = measure else {
            saves.remove(&node);
            continue;
        };
        let entry = saves.entry(node).or_insert(NodeSave {
            startup,
            baseline: running,
            running,
        });
        if entry.startup != startup {
            // The node was saved (or its startup-config was replaced):
            // from now on this is what a restart would reproduce.
            entry.startup = startup;
            entry.baseline = running;
        }
        entry.running = running;
    }
}

fn measure_configs(lab: &Lab, nodes: &[NodeId]) -> Vec<Measure> {
    nodes
        .iter()
        .map(|&node| {
            let measure = match (lab.running_config(node), lab.startup_config(node)) {
                (Ok(running), Ok(startup)) => Some((hash(&running), hash(&startup))),
                _ => None,
            };
            (node, measure)
        })
        .collect()
}

/// The nodes that have configurations to compare.
fn configured_nodes(lab: &Lab) -> Vec<NodeId> {
    lab.snapshot()
        .nodes
        .into_iter()
        .filter(|node| node.cli == CliKind::Ios)
        .map(|node| node.id)
        .collect()
}

fn hash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// `Lab::settle(max_us)`, a slice at a time so that it can be abandoned:
/// `false` when `cancel` fired first (the lab was stopped or deleted, or the
/// application is shutting down), which on a large lab saves minutes of work
/// nobody would see, and lets the application exit without waiting for them.
fn settle(sim: &mut Lab, max_us: u64, cancel: &CancellationToken) -> bool {
    let deadline = sim.now().saturating_add(max_us);
    loop {
        if cancel.is_cancelled() {
            return false;
        }
        let before = sim.now();
        if before >= deadline {
            return true;
        }
        let slice = SETTLE_SLICE_US.min(deadline - before);
        sim.settle(slice);
        // `settle` stops short of its deadline only once the network is quiet.
        if sim.now() < before + slice {
            return true;
        }
    }
}

/// Power every node off, and the ones that were on back on, so that each
/// boots from its startup configuration; `false` when `cancel` fired first.
fn reboot_every_node(sim: &mut Lab, cancel: &CancellationToken) -> bool {
    let nodes = sim.snapshot().nodes;
    for node in &nodes {
        if cancel.is_cancelled() {
            return false;
        }
        sim.set_power(node.id, false);
    }
    for node in nodes.iter().filter(|node| node.powered) {
        if cancel.is_cancelled() {
            return false;
        }
        sim.set_power(node.id, true);
    }
    true
}

// ------------------------------------------------------------------ starting

pub fn running(app: &App, id: &str) -> Option<Arc<RunningLab>> {
    app.state::<LabsState>()
        .labs
        .lock()
        .running
        .get(id)
        .cloned()
}

/// Whether the lab is being loaded right now. It is a stopped one to whoever
/// reads or edits it, until it runs.
pub fn starting(app: &App, id: &str) -> bool {
    app.state::<LabsState>()
        .labs
        .lock()
        .loading
        .contains_key(id)
}

/// The running lab, or a refusal that says to start it.
pub fn require_running(app: &App, id: &str) -> AppResult<Arc<RunningLab>> {
    if let Some(lab) = running(app, id) {
        return Ok(lab);
    }
    let record = model::load(app, id)?;
    Err(AppError::unavailable(format!(
        "the lab `{}` is not running; start it first",
        record.name()
    )))
}

/// A place among the labs that may run at once, held while a lab loads and
/// given back if the load fails or is abandoned.
struct Place {
    app: App,
    state: Arc<LabsState>,
    id: String,
    cancel: CancellationToken,
    filled: bool,
}

impl Place {
    fn take(
        app: &App,
        record: &LabRecord,
        limit: usize,
        cancel: &CancellationToken,
    ) -> AppResult<Place> {
        let state = app.state::<LabsState>();
        let mut labs = state.labs.lock();
        if labs.running.len() + labs.loading.len() >= limit {
            return Err(AppError::conflict(format!(
                "{} already, and no more may at once; stop one before starting `{}`",
                match limit {
                    1 => "1 lab runs".to_string(),
                    limit => format!("{limit} labs run"),
                },
                record.name()
            )));
        }
        labs.loading.insert(record.id.clone(), cancel.clone());
        drop(labs);
        publish_changed(app, &record.id, "starting");
        Ok(Place {
            app: app.clone(),
            state,
            id: record.id.clone(),
            cancel: cancel.clone(),
            filled: false,
        })
    }

    /// The lab is loaded: it runs now, in the place it held.
    fn fill(mut self, lab: Arc<RunningLab>) {
        let mut labs = self.state.labs.lock();
        labs.loading.remove(&self.id);
        labs.running.insert(self.id.clone(), lab);
        self.filled = true;
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if self.filled {
            return;
        }
        // Also when nobody waits for the start any more (a client that went
        // away): the work is for nobody, and a screen that shows the lab as
        // being started has to hear that it is not.
        self.cancel.cancel();
        self.state.labs.lock().loading.remove(&self.id);
        publish_changed(&self.app, &self.id, "not_started");
    }
}

/// Start a lab if it is not running already; the running lab.
///
/// A lab that runs is returned at once, waiting for nothing: every console
/// opened on a lab comes this way. Loading, booting every device and
/// settling the control plane, minutes for a large lab, happen on a blocking
/// thread behind a gate of that lab's own, so a start holds up nothing about
/// another lab: not its consoles, not its start.
///
/// A lab whose devices were never read ([`LabRecord::first_read`]) has them
/// read and backed up once now, by a job of its own.
pub async fn start(app: &App, id: &str) -> AppResult<Arc<RunningLab>> {
    let (lab, started) = bring_up(app, id).await?;
    if started {
        ready::first_read(app, &lab);
    }
    Ok(lab)
}

/// [`start`] for whoever reads the lab's devices itself afterwards; whether
/// it was this call that started it.
pub async fn bring_up(app: &App, id: &str) -> AppResult<(Arc<RunningLab>, bool)> {
    if let Some(lab) = running(app, id) {
        return Ok((lab, false));
    }
    let state = app.state::<LabsState>();
    let gate = Arc::clone(state.labs.lock().gates.entry(id.to_string()).or_default());
    let stops = gate.stopped.load(Ordering::Relaxed);
    let _turn = gate.turn.lock().await;
    // Another start of this lab may have finished while this one waited.
    if let Some(lab) = running(app, id) {
        return Ok((lab, false));
    }
    let record = model::load(app, id)?;
    if gate.stopped.load(Ordering::Relaxed) != stops {
        return Err(stopped_while_starting(record.name()));
    }
    let settings = model::settings(app);
    // The lab's own token from the first moment, so that a stop, or shutting
    // the application down, abandons a long settle rather than waiting for it.
    let cancel = app.shutdown_token().child_token();
    let limit = settings.max_running.max(1) as usize;
    let place = Place::take(app, &record, limit, &cancel)?;
    let lab = load_and_run(app, &state, record, &settings, place, cancel).await?;
    Ok((lab, true))
}

/// What whoever started a lab is told when somebody stopped it before it ran.
fn stopped_while_starting(name: &str) -> AppError {
    AppError::new(
        "cancelled",
        format!("the lab `{name}` was stopped while it was being started"),
    )
}

/// What `load` made on a thread of its own; `None` when it gave up, and as
/// soon as the lab was stopped. The thread looks for that between two slices
/// only, and in a large lab the slice in which every router hears of every
/// other takes most of the whole start: nobody who pressed Stop waits for the
/// end of it.
async fn unless_stopped<T: Send + 'static>(
    stopped: &CancellationToken,
    load: impl FnOnce() -> Result<Option<T>, nocturne_netsim::LabError> + Send + 'static,
) -> AppResult<Option<T>> {
    tokio::select! {
        biased;
        () = stopped.cancelled() => Ok(None),
        loaded = tokio::task::spawn_blocking(load) => loaded
            .map_err(|err| AppError::internal(format!("the lab could not be loaded: {err}")))?
            .map_err(model::sim_error),
    }
}

/// The part of [`bring_up`] that takes long: load the lab, let it converge and
/// make it the running one.
async fn load_and_run(
    app: &App,
    state: &Arc<LabsState>,
    mut record: LabRecord,
    settings: &Settings,
    place: Place,
    cancel: CancellationToken,
) -> AppResult<Arc<RunningLab>> {
    let id = record.id.clone();
    let id = id.as_str();

    let settle_us = settings.settle_s.clamp(1, 600).saturating_mul(1_000_000);
    let realistic = settings.realistic_timers;
    let mut loads = 0;
    let lab = loop {
        loads += 1;
        let spec = record.spec.clone();
        let abandon = cancel.clone();
        let built = unless_stopped(&cancel, move || {
            let mut lab = Lab::from_spec(&spec)?;
            lab.set_realistic_timers(realistic);
            if !settle(&mut lab, settle_us, &abandon) {
                return Ok(None);
            }
            let measured = measure_configs(&lab, &configured_nodes(&lab));
            Ok(Some((lab, measured)))
        })
        .await?;
        if app.shutdown_token().is_cancelled() {
            return Err(AppError::unavailable("the application is shutting down"));
        }

        // Until now the lab was a stopped one to everybody else, and a
        // stopped lab is edited (or deleted) in its record. Under the
        // record's lock nobody does, until the lab is seen to run and is
        // edited there. What was drawn while it loaded is not in what was
        // loaded, and the next save would have wiped it out: load it again.
        let lock = state.record_lock(id);
        let _nobody_edits = lock.lock();
        let now = model::load(app, id)?;
        // A stop comes under this lock as well: from here on it finds the lab
        // running, and whatever it ended before is seen here.
        let Some((mut built, measured)) = built.filter(|_| !cancel.is_cancelled()) else {
            return Err(stopped_while_starting(now.name()));
        };
        if !redraw(&mut built, &record.spec, &now.spec) {
            if loads == MAX_LOADS {
                return Err(AppError::conflict(format!(
                    "the lab `{}` was changed each time it had been loaded; start it again once \
                     the changes are done",
                    now.name()
                )));
            }
            record = now;
            continue;
        }
        record = now;
        let lab = Arc::new(RunningLab::new(
            record.id.clone(),
            built,
            settings,
            cancel.clone(),
        ));
        lab.rebaseline(measured);
        // The devices may need creating (a lab that was imported while
        // stopped). Before the lab is seen to run, so that a failure here
        // leaves no lab running without a ticker.
        devices::sync(app, &record)?;
        refresh_devices(app, &lab, &record)?;
        place.fill(lab.clone());
        break lab;
    };

    app.spawn("labs.ticker", ticker(app.clone(), lab.clone()));
    app.audit(
        "labs.start",
        None,
        format!("Started lab `{}`", record.name()),
        json!({"lab_id": record.id}),
    );
    publish_changed(app, &record.id, "started");
    Ok(lab)
}

/// Bring a lab that was loaded from `loaded` in line with `now`, where the two
/// differ only in how the lab is drawn and described: whoever tidies the canvas
/// while a large lab starts must not have it loaded all over again. `false`,
/// and nothing done, where the network itself is another.
fn redraw(sim: &mut Lab, loaded: &LabSpec, now: &LabSpec) -> bool {
    let mut as_loaded = now.clone();
    as_loaded.name.clone_from(&loaded.name);
    as_loaded.description.clone_from(&loaded.description);
    as_loaded.notes.clone_from(&loaded.notes);
    for (node, was) in as_loaded.nodes.iter_mut().zip(&loaded.nodes) {
        (node.x, node.y) = (was.x, was.y);
    }
    if as_loaded != *loaded {
        return false;
    }
    sim.set_description(&now.description);
    sim.set_notes(now.notes.clone());
    for node in &now.nodes {
        if let Some(id) = sim.node_by_name(&node.name) {
            sim.move_node(id, node.x, node.y);
        }
    }
    true
}

/// Reboot every node of a running lab from its startup configuration and let
/// the network converge again. On a large lab that is minutes, spent on a
/// blocking thread: meanwhile the lab refuses whatever needs its simulator,
/// saying it is being reset, its consoles wait, and nothing else does.
pub async fn reset(app: &App, lab: &Arc<RunningLab>, name: &str) -> AppResult<()> {
    let settle_us = model::settings(app)
        .settle_s
        .clamp(1, 600)
        .saturating_mul(1_000_000);
    let refusal =
        format!("the lab `{name}` is being reset; try again once every node has rebooted");
    let me = Arc::clone(lab);
    let finished = lab
        .away(refusal, move |sim, cancel| {
            if !reboot_every_node(sim, cancel) || !settle(sim, settle_us, cancel) {
                return false;
            }
            // Before the simulator is back, so that no tick in between sees
            // the old baselines against the new configurations.
            me.rebaseline(measure_configs(sim, &configured_nodes(sim)));
            true
        })
        .await?;
    if !finished {
        return Err(AppError::conflict(format!(
            "the lab `{name}` was not reset: {}",
            lab.closing_reason()
        )));
    }
    lab.touch();
    Ok(())
}

/// Stop a lab: its specification is written back first, so what was saved on a
/// console survives and an unsaved running configuration does not. A lab that
/// is still being started does not start: the record has all there is of it.
pub fn stop(app: &App, id: &str) -> AppResult<Vec<String>> {
    let record = model::load(app, id)?;
    let (lab, unsaved) = {
        // In one go: an edit in between would be made to a simulator that is
        // about to be thrown away, and a second stop that waited here must not
        // write this one's lab over what was done since.
        let state = app.state::<LabsState>();
        let lock = state.record_lock(id);
        let _nobody_edits = lock.lock();
        let Some(lab) = running(app, id) else {
            if end_loading(&state, id) {
                app.audit(
                    "labs.stop",
                    None,
                    format!("Stopped lab `{}` while it was being started", record.name()),
                    json!({"lab_id": id}),
                );
            }
            return Ok(Vec::new());
        };
        // Refused only while a reset has the simulator, and then every node is
        // rebooting from its saved configuration: nothing unsaved is left to
        // lose.
        let unsaved = lab.unsaved_nodes().unwrap_or_default();
        change_locked(app, id, |record| {
            take_spec(&lab, record);
            Ok(())
        })?;
        state.labs.lock().running.remove(id);
        (lab, unsaved)
    };
    lab.close("the lab was stopped");
    app.audit(
        "labs.stop",
        None,
        format!("Stopped lab `{}`", record.name()),
        json!({"lab_id": id, "unsaved_nodes": unsaved}),
    );
    publish_changed(app, id, "stopped");
    Ok(unsaved)
}

/// End the start that is under way, and with it those that wait for it;
/// whether there was one.
fn end_loading(state: &LabsState, id: &str) -> bool {
    let labs = state.labs.lock();
    let Some(loading) = labs.loading.get(id) else {
        return false;
    };
    loading.cancel();
    if let Some(gate) = labs.gates.get(id) {
        gate.stopped.fetch_add(1, Ordering::Relaxed);
    }
    true
}

/// Stop a lab without writing anything back (it is about to be deleted).
pub fn discard(app: &App, id: &str, reason: &str) {
    let state = app.state::<LabsState>();
    let lab = {
        let mut labs = state.labs.lock();
        labs.gates.remove(id);
        labs.running.remove(id)
    };
    if let Some(lab) = lab {
        lab.close(reason);
    }
}

/// Change a lab's record: read, changed and written back in one go, and not
/// written at all when nothing changed. A lab is written by whoever edits it,
/// by its autosave and by a job that has finished with it, and each knows only
/// its own part: none may write back what it read before another's change.
///
/// Never called from inside [`RunningLab::with`]: writing a running lab back
/// takes these two locks in the other order.
pub fn change_record<T>(
    app: &App,
    id: &str,
    change: impl FnOnce(&mut LabRecord) -> AppResult<T>,
) -> AppResult<T> {
    let lock = app.state::<LabsState>().record_lock(id);
    let _one_at_a_time = lock.lock();
    change_locked(app, id, change)
}

/// [`change_record`] for whoever holds the record's lock already.
fn change_locked<T>(
    app: &App,
    id: &str,
    change: impl FnOnce(&mut LabRecord) -> AppResult<T>,
) -> AppResult<T> {
    let mut record = model::load(app, id)?;
    let before = record.clone();
    let outcome = change(&mut record)?;
    if record != before {
        model::save(app, &mut record)?;
    }
    Ok(outcome)
}

/// Take a lab's record out of the store, so that nobody who had read it before
/// writes it back afterwards.
pub fn delete_record(app: &App, id: &str) -> AppResult<()> {
    let state = app.state::<LabsState>();
    let lock = state.record_lock(id);
    let _one_at_a_time = lock.lock();
    app.store().delete(model::COLLECTION, id)?;
    // Only now: a start that ends here finds no lab, and says so.
    end_loading(&state, id);
    state.records.lock().remove(id);
    Ok(())
}

/// Write the running lab's specification back to the store, keeping the name
/// and description the record holds (the simulator has no setter for the name).
pub fn save_spec(app: &App, lab: &RunningLab) -> AppResult<()> {
    // Before it is read: an edit made while this is being written is for the
    // next save, and must not be taken for saved.
    lab.dirty.store(false, Ordering::Relaxed);
    change_record(app, &lab.id, |record| {
        // Stopped while this waited for its turn: the stop has written the
        // lab back, and what the record holds by now may be an edit made to
        // the stopped lab.
        if running(app, &lab.id).is_some_and(|now| std::ptr::eq(&*now, lab)) {
            take_spec(lab, record);
        }
        Ok(())
    })
    .inspect_err(|_| lab.dirty.store(true, Ordering::Relaxed))
}

fn take_spec(lab: &RunningLab, record: &mut LabRecord) {
    let mut spec = lab.spec();
    spec.name = record.spec.name.clone();
    spec.description = record.spec.description.clone();
    record.spec = spec;
}

/// Bring the stored specification and the inventory in line with a lab that
/// has just been edited: a running lab is written back first, so the devices
/// are created for the nodes that are really there.
pub fn settle_devices(app: &App, lab_id: &str) -> AppResult<()> {
    if let Some(lab) = running(app, lab_id) {
        save_spec(app, &lab)?;
    }
    // A start brings the devices in line as well: two at once would both
    // create the new ones.
    let lock = app.state::<LabsState>().record_lock(lab_id);
    let _one_at_a_time = lock.lock();
    let record = model::load(app, lab_id)?;
    devices::sync(app, &record)?;
    if let Some(lab) = running(app, lab_id) {
        refresh_devices(app, &lab, &record)?;
    }
    Ok(())
}

/// Rebuild the node → device map from the inventory.
pub fn refresh_devices(app: &App, lab: &RunningLab, record: &LabRecord) -> AppResult<()> {
    let by_node = devices::device_ids(app, &record.id)?;
    let by_id = lab.with(|sim| {
        by_node
            .iter()
            .filter_map(|(node, device)| Some((sim.node_by_name(node)?, device.clone())))
            .collect()
    })?;
    *lab.devices.write() = by_id;
    Ok(())
}

// -------------------------------------------------------------------- ticker

/// One link's state as the canvas draws it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LinkLight {
    pub id: LinkId,
    pub up: bool,
    pub a_light: Light,
    pub b_light: Light,
    pub bps_ab: u64,
    pub bps_ba: u64,
}

fn link_lights(snapshot: &LabSnapshot) -> Vec<LinkLight> {
    snapshot
        .links
        .iter()
        .map(|link| LinkLight {
            id: link.id,
            up: link.up,
            a_light: link.a_light,
            b_light: link.b_light,
            bps_ab: link.bps_ab,
            bps_ba: link.bps_ba,
        })
        .collect()
}

/// One message a simulated device logged.
struct SyslogLine {
    severity: u8,
    /// `%LINK-3-UPDOWN`.
    source: String,
    message: String,
    /// The message as the device formats it, timestamp included.
    line: String,
    sim_time: u64,
}

/// Lines handed to `logs.ingest` in one call. The pipeline refuses a call
/// of more than 10,000 lines whole (`docs/dev/features/logs.md`; the number
/// cannot be imported, features do not link), and nothing bounds how many
/// lines one tick brings: stay well inside it.
const INGEST_LINES_PER_CALL: usize = 5_000;

/// Hand the simulator's syslog lines on. A simulated device has no socket to
/// send from, so its lines are given to the log pipeline by name
/// (`logs.ingest`), where they take the path a datagram from hardware takes:
/// parsing, rules, signals, the live tail. In a build without the logs
/// feature they are written to the log store directly, so a lab's messages
/// are still there to read.
async fn deliver_syslog(
    app: &App,
    lab_id: &str,
    now: i64,
    batches: Vec<(Option<String>, Vec<SyslogLine>)>,
) {
    for (device_id, lines) in batches {
        // How many of the lines the pipeline has dealt with, by taking them
        // or by refusing them.
        let mut settled = 0;
        if let Some(device) = &device_id {
            for chunk in lines.chunks(INGEST_LINES_PER_CALL) {
                let text: Vec<&str> = chunk.iter().map(|line| line.line.as_str()).collect();
                match app
                    .rpc("logs.ingest", json!({"device_id": device, "lines": text}))
                    .await
                {
                    Ok(_) => settled += chunk.len(),
                    Err(err) if err.code == "unknown_method" => break,
                    Err(err) => {
                        // The pipeline is there and said no (the device went
                        // away under us, say): writing around it would undo
                        // its answer, and what it refused once it will refuse
                        // again, so the rest is not tried. The message is
                        // another feature's and may quote the line: only the
                        // kind of refusal is logged.
                        tracing::warn!(
                            code = err.code,
                            lines = lines.len() - settled,
                            "the log pipeline refused lab syslog lines"
                        );
                        settled = lines.len();
                        break;
                    }
                }
            }
        }
        // No pipeline in this build, or a node that has no inventory device
        // (the pipeline takes lines for a device only).
        for line in lines.into_iter().skip(settled) {
            let entry = LogEntry {
                id: 0,
                ts: now,
                stream: "syslog".into(),
                device_id: device_id.clone(),
                severity: Some(line.severity),
                source: line.source,
                message: line.message,
                body: Some(json!({"line": line.line, "lab_id": lab_id, "sim_time": line.sim_time})),
            };
            if let Err(err) = app.store().log_append(&entry) {
                tracing::warn!(%err, "a lab syslog line could not be stored");
            }
        }
    }
}

struct Step {
    events: Vec<LabEvent>,
    lights: Option<Vec<LinkLight>>,
    sim_time: u64,
}

/// What `labs.tick` last told, and when: decides what is worth telling next.
#[derive(Default)]
struct Told {
    /// When the links were last looked at, which is what costs something.
    looked: i64,
    published: i64,
    lights: Vec<LinkLight>,
    sim_time: u64,
}

impl Told {
    /// Whether it is time to look at the links again.
    fn due(&self, now: i64) -> bool {
        now - self.looked >= TICK_EVENT_MS
    }

    /// The payload of the next `labs.tick`, or nothing when there is nothing
    /// new to say: the links when a light or a rate is not what it was, and
    /// about once a second the time alone, unless the lab is paused.
    fn next(
        &mut self,
        lab_id: &str,
        now: i64,
        lights: Vec<LinkLight>,
        sim_time: u64,
    ) -> Option<serde_json::Value> {
        self.looked = now;
        let changed = lights != self.lights;
        // The clock on the screen shows whole seconds. The links are looked at
        // every 250 ms or a little more, so the wait is measured half a look
        // short: a lab that runs at its own speed must not leave out a second
        // now and then.
        let second = |time: u64| time / 1_000_000;
        let clock_due = second(sim_time) != second(self.sim_time)
            && now - self.published > CLOCK_EVENT_MS - TICK_EVENT_MS / 2;
        if !changed && !clock_due {
            return None;
        }
        self.published = now;
        self.sim_time = sim_time;
        let mut payload = json!({"lab_id": lab_id, "sim_time": sim_time});
        if changed {
            payload["links"] = json!(lights);
            self.lights = lights;
        }
        Some(payload)
    }
}

async fn ticker(app: App, lab: Arc<RunningLab>) {
    let mut settings = model::settings(&app);
    let mut interval = tokio::time::interval(tick_period(&settings));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut ticks: u64 = 0;
    let mut told = Told::default();
    let mut last_changed_event = 0_i64;
    let mut last_packet_event = 0_i64;
    let mut changed_reason: Option<&'static str> = None;
    let mut dirty_since: Option<i64> = None;

    loop {
        tokio::select! {
            _ = lab.cancel.cancelled() => break,
            _ = interval.tick() => {}
        }
        ticks += 1;
        if ticks.is_multiple_of(SETTINGS_EVERY) {
            let fresh = model::settings(&app);
            if tick_period(&fresh) != tick_period(&settings) {
                interval = tokio::time::interval(tick_period(&fresh));
                interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            }
            settings = fresh;
        }
        let now = now_ms();
        let want_lights = told.due(now);
        // `advance` counts microseconds; a tick is `tick_ms × speed` of them.
        let micros =
            (settings.tick_ms.clamp(5, 1_000) as f64 * 1_000.0 * f64::from(lab.speed())) as u64;

        let step = lab.with(|sim| {
            if micros > 0 {
                sim.advance(micros);
            }
            let events = sim.take_events();
            Step {
                events,
                lights: want_lights.then(|| link_lights(&sim.snapshot())),
                sim_time: sim.now(),
            }
        });
        // A reset has the simulator: there is nothing to advance, and the
        // consoles wait for it to come back rather than for a tick.
        let Ok(step) = step else {
            continue;
        };

        // Everything below runs with the simulator unlocked.
        let mut changed_nodes: Vec<NodeId> = Vec::new();
        let mut packets: Vec<PacketEvent> = Vec::new();
        let mut syslog: Vec<(Option<String>, Vec<SyslogLine>)> = Vec::new();
        for event in step.events {
            match event {
                LabEvent::Syslog {
                    node,
                    severity,
                    facility,
                    mnemonic,
                    message,
                    line,
                    time,
                } => {
                    let device_id = lab.devices.read().get(&node).cloned();
                    let line = SyslogLine {
                        severity,
                        source: format!("%{facility}-{severity}-{mnemonic}"),
                        message,
                        line,
                        sim_time: time,
                    };
                    // One batch per device, lines in the order they were logged.
                    match syslog.iter_mut().find(|(device, _)| *device == device_id) {
                        Some((_, lines)) => lines.push(line),
                        None => syslog.push((device_id, vec![line])),
                    }
                }
                LabEvent::Packet(event) => packets.push(event),
                LabEvent::NodeChanged { node } => {
                    changed_nodes.push(node);
                    changed_reason = Some("node");
                    lab.touch();
                }
                LabEvent::LinkState { .. } => {
                    changed_reason.get_or_insert("topology");
                    lab.touch();
                }
                LabEvent::TraceDone { trace, ok, summary } => {
                    app.publish(
                        "labs.trace_done",
                        &json!({"lab_id": lab.id, "trace_id": trace, "ok": ok, "summary": summary}),
                    );
                    lab.record_trace(TraceEnd {
                        trace_id: trace,
                        ok,
                        summary,
                    });
                }
            }
        }
        deliver_syslog(&app, &lab.id, now, syslog).await;
        // `write memory` changes nothing a device would announce, so the
        // nodes somebody typed on are looked at too, and all of them now and
        // then.
        changed_nodes.extend(lab.measure.lock().drain(..));
        if ticks.is_multiple_of(SETTINGS_EVERY) {
            changed_nodes.extend(lab.saves.lock().keys().copied());
        }
        if !changed_nodes.is_empty() {
            changed_nodes.sort_unstable();
            changed_nodes.dedup();
            lab.refresh_saves(&changed_nodes);
        }
        lab.record_packets(packets);
        if now - last_packet_event >= PACKET_EVENT_MS {
            last_packet_event = now;
            publish_packets(&app, &lab);
        }
        if let Some(lights) = step.lights
            && let Some(payload) = told.next(&lab.id, now, lights, step.sim_time)
        {
            app.publish("labs.tick", &payload);
        }
        if let Some(reason) = changed_reason
            && now - last_changed_event >= CHANGED_EVENT_MS
        {
            last_changed_event = now;
            changed_reason = None;
            publish_changed(&app, &lab.id, reason);
        }
        // Autosave once the lab has been quiet for a moment.
        match (lab.dirty.load(Ordering::Relaxed), dirty_since) {
            (true, None) => dirty_since = Some(now),
            (true, Some(since)) if now - since >= settings.autosave_ms as i64 => {
                dirty_since = None;
                if let Err(err) = save_spec(&app, &lab) {
                    tracing::warn!(%err, lab = %lab.id, "a lab could not be saved");
                }
            }
            (false, _) => dirty_since = None,
            _ => {}
        }
        lab.wake.send_modify(|seen| *seen = seen.wrapping_add(1));
    }
    // Stopped: let the consoles of this lab shut down tidily.
    lab.wake.send_modify(|seen| *seen = seen.wrapping_add(1));
}

fn tick_period(settings: &Settings) -> Duration {
    Duration::from_millis(settings.tick_ms.clamp(5, 1_000))
}

fn publish_packets(app: &App, lab: &RunningLab) {
    let (pending, forgotten) = {
        let mut buffer = lab.packets.lock();
        let sent = buffer.sent_seq;
        let batch: Vec<PacketEvent> = buffer
            .events
            .iter()
            .filter(|event| sent.is_none_or(|sent| follows(event.seq, sent)))
            .take(PACKET_BATCH)
            .cloned()
            .collect();
        if let Some(last) = batch.last() {
            buffer.sent_seq = Some(last.seq);
        }
        (batch, buffer.forgotten)
    };
    // What `labs.packets` takes as `after_seq` to carry on from this batch.
    let Some(next_seq) = pending.last().map(|event| event.seq) else {
        return;
    };
    app.publish(
        "labs.packets",
        &json!({
            "lab_id": lab.id,
            "events": pending,
            "next_seq": next_seq,
            "forgotten": forgotten,
        }),
    );
}

pub fn publish_changed(app: &App, lab_id: &str, reason: &str) {
    app.publish("labs.changed", &json!({"lab_id": lab_id, "reason": reason}));
}

// --------------------------------------------------------------------- edits

/// Apply a change to a lab whether or not it is running: a running lab is
/// edited in place, a stopped one through a temporary simulator so that every
/// validation rule is the simulator's own. Which of the two it is, is decided
/// under the record's lock, where a start and a stop change it.
pub fn edit<T>(app: &App, id: &str, change: impl FnOnce(&mut Lab) -> AppResult<T>) -> AppResult<T> {
    let lock = app.state::<LabsState>().record_lock(id);
    let _one_at_a_time = lock.lock();
    edit_locked(app, id, change)
}

/// [`edit`] for a change that gives a node another name, `(old, new)` in its
/// answer: what goes by the node's name goes with it, before anybody else gets
/// at the lab. A start that came in between would find a device whose node is
/// gone, and a node without a device: it would delete the one, with everything
/// that was ever collected from it, and create another.
pub fn edit_and_rename<T>(
    app: &App,
    id: &str,
    change: impl FnOnce(&mut Lab) -> AppResult<(T, String, String)>,
) -> AppResult<T> {
    let lock = app.state::<LabsState>().record_lock(id);
    let _one_at_a_time = lock.lock();
    let (outcome, was, name) = edit_locked(app, id, change)?;
    let record = change_locked(app, id, |record| {
        if let Some(copy) = record.copies.remove(&was) {
            record.copies.insert(name.clone(), copy);
        }
        Ok(record.clone())
    })?;
    devices::rename_node(app, &record, &was, &name)?;
    Ok(outcome)
}

/// [`edit`] for whoever holds the record's lock already.
fn edit_locked<T>(
    app: &App,
    id: &str,
    change: impl FnOnce(&mut Lab) -> AppResult<T>,
) -> AppResult<T> {
    if let Some(lab) = running(app, id) {
        let outcome = lab.try_with(change)?;
        lab.touch();
        return Ok(outcome);
    }
    change_locked(app, id, |record| {
        let mut lab = Lab::from_spec(&record.spec).map_err(model::sim_error)?;
        let outcome = change(&mut lab)?;
        let mut spec = lab.to_spec();
        spec.name = record.spec.name.clone();
        spec.description = record.spec.description.clone();
        record.spec = spec;
        Ok(outcome)
    })
}

/// The lab's current specification: from the running simulator if it is
/// running, from the store if it is not.
pub fn current_spec(app: &App, id: &str) -> AppResult<(LabRecord, LabSpec)> {
    let record = model::load(app, id)?;
    let spec = match running(app, id) {
        Some(lab) => {
            let mut spec = lab.spec();
            spec.name = record.spec.name.clone();
            spec.description = record.spec.description.clone();
            spec
        }
        None => record.spec.clone(),
    };
    Ok((record, spec))
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use nocturne_app::AppError;
    use nocturne_app::store::LogQuery;
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct IngestParams {
        device_id: String,
        lines: Vec<String>,
    }

    /// What a stand-in for the logs feature was handed, call by call.
    type Calls = Arc<Mutex<Vec<(String, Vec<String>)>>>;

    /// An app whose `logs.ingest` keeps the limit the logs specification
    /// states: more than 10,000 lines in one call are refused whole.
    fn app_with_pipeline() -> (App, Calls) {
        let calls = Calls::default();
        let seen = calls.clone();
        let mut builder = nocturne_app::testing::builder();
        builder
            .router
            .add("logs.ingest", move |_: App, params: IngestParams| {
                let seen = seen.clone();
                async move {
                    if params.lines.len() > 10_000 {
                        return Err(AppError::invalid("at most 10000 lines in one call"));
                    }
                    let stored = params.lines.len();
                    seen.lock().unwrap().push((params.device_id, params.lines));
                    Ok(json!({ "stored": stored }))
                }
            });
        (builder.build(), calls)
    }

    fn lines(count: usize) -> Vec<SyslogLine> {
        (0..count)
            .map(|n| SyslogLine {
                severity: 5,
                source: "%SYS-5-CONFIG_I".into(),
                message: format!("message {n}"),
                line: format!("*Mar  1 00:00:01.000: %SYS-5-CONFIG_I: message {n}"),
                sim_time: 1_000_000,
            })
            .collect()
    }

    fn stored(app: &App) -> Vec<LogEntry> {
        app.store()
            .log_query(&LogQuery {
                stream: Some("syslog".into()),
                limit: Some(100_000),
                ..LogQuery::default()
            })
            .unwrap()
    }

    #[tokio::test]
    async fn a_flood_of_lab_syslog_reaches_the_pipeline_whole_and_in_order() {
        let (app, calls) = app_with_pipeline();
        // Far more than the pipeline takes in one call, and a second device
        // behind it whose few lines must not be held up or mixed in.
        let batches = vec![
            (Some("dev-a".to_string()), lines(23_456)),
            (Some("dev-b".to_string()), lines(3)),
        ];
        deliver_syslog(&app, "lab", 0, batches).await;

        let calls = calls.lock().unwrap().clone();
        assert!(calls.iter().all(|(_, lines)| lines.len() <= 10_000));
        let of = |device: &str| -> Vec<String> {
            calls
                .iter()
                .filter(|(to, _)| to == device)
                .flat_map(|(_, lines)| lines.clone())
                .collect()
        };
        let expected: Vec<String> = lines(23_456).into_iter().map(|l| l.line).collect();
        assert_eq!(of("dev-a").len(), 23_456);
        assert!(
            of("dev-a") == expected,
            "every line once, in the order logged"
        );
        assert_eq!(of("dev-b").len(), 3);
        // The pipeline owns them: nothing was also written around it.
        assert_eq!(stored(&app).len(), 0);
    }

    /// A captured event as the simulator numbers it.
    fn captured(seq: u32) -> PacketEvent {
        PacketEvent {
            trace: None,
            pdu: u64::from(seq),
            seq,
            time: 0,
            kind: nocturne_netsim::PacketEventKind::Forwarded,
            at: 1,
            from: None,
            link: None,
            protocol: "ICMP".into(),
            summary: format!("frame {seq}"),
            layers: Vec::new(),
            decision: "forwarded".into(),
            interface: String::new(),
            parent: 0,
        }
    }

    /// A running lab with nothing in it, whose capture buffer the tests fill
    /// the way the ticker does.
    async fn running_empty_lab() -> (App, Arc<RunningLab>) {
        let mut builder = nocturne_app::testing::builder();
        crate::init(&mut builder);
        let app = builder.build();
        let view = app
            .rpc("labs.create", json!({"name": "Capture"}))
            .await
            .unwrap();
        let id = view["id"].as_str().unwrap().to_string();
        app.rpc("labs.start", json!({ "id": id })).await.unwrap();
        let lab = running(&app, &id).expect("the lab runs");
        (app, lab)
    }

    /// The names of the nodes in the lab's record.
    fn kept(app: &App, id: &str) -> Vec<String> {
        let spec = model::load(app, id).unwrap().spec;
        spec.nodes.into_iter().map(|node| node.name).collect()
    }

    async fn add_node(app: &App, lab: &str, name: &str) {
        app.rpc(
            "labs.node.add",
            json!({"lab_id": lab, "model": "switch", "name": name, "x": 0.0, "y": 0.0}),
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn an_edit_made_while_a_lab_is_being_written_is_left_for_the_next_writing() {
        let (app, lab) = running_empty_lab().await;
        // No ticker: it saves by itself and would be the next writing.
        lab.cancel.cancel();
        lab.touch();
        let lock = app.state::<LabsState>().record_lock(&lab.id);
        let held = lock.lock();
        let writing = std::thread::spawn({
            let (app, lab) = (app.clone(), lab.clone());
            move || save_spec(&app, &lab)
        });
        // It has begun when it has taken the mark away, and waits for its turn.
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while lab.dirty.load(Ordering::Relaxed) {
            assert!(
                std::time::Instant::now() < deadline,
                "the mark is taken away before the lab is read, not after"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        lab.touch();
        drop(held);
        writing.join().unwrap().unwrap();
        assert!(lab.dirty.load(Ordering::Relaxed));
    }

    /// A start ends by bringing the inventory in line with the lab, and here it
    /// always comes while a node is being given another name.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_start_that_ends_while_a_node_is_renamed_keeps_the_nodes_device() {
        let (app, lab) = running_empty_lab().await;
        app.rpc("labs.stop", json!({ "id": lab.id })).await.unwrap();
        add_node(&app, &lab.id, "SW0").await;
        let device = devices::device_ids(&app, &lab.id).unwrap()["SW0"].clone();

        for round in 1..=40 {
            let (was, name) = (format!("SW{}", round - 1), format!("SW{round}"));
            let (coming, arrived) = std::sync::mpsc::channel();
            let finishing = std::thread::spawn({
                let (app, id) = (app.clone(), lab.id.clone());
                move || {
                    arrived.recv().unwrap();
                    settle_devices(&app, &id).unwrap();
                }
            });
            edit_and_rename(&app, &lab.id, |sim| {
                coming.send(()).unwrap();
                // Long enough for it to stand in the queue for its turn.
                std::thread::sleep(Duration::from_millis(5));
                let node = sim.node_by_name(&was).unwrap();
                sim.rename_node(node, &name).map_err(model::sim_error)?;
                Ok(((), was.clone(), name.clone()))
            })
            .unwrap();
            finishing.join().unwrap();
            let kept = devices::device_ids(&app, &lab.id).unwrap();
            assert_eq!(kept.len(), 1, "round {round}: {kept:?}");
            assert_eq!(kept.get(&name), Some(&device), "round {round}");
        }
    }

    #[tokio::test]
    async fn a_stopped_start_does_not_wait_for_what_the_simulator_is_in_the_middle_of() {
        let stopped = CancellationToken::new();
        let (done, waiting) = std::sync::mpsc::channel::<()>();
        let load = tokio::spawn({
            let stopped = stopped.clone();
            async move {
                unless_stopped(&stopped, move || {
                    let _ = waiting.recv();
                    Ok(Some("a lab"))
                })
                .await
            }
        });
        tokio::task::yield_now().await;
        stopped.cancel();
        let answer = tokio::time::timeout(Duration::from_secs(10), load).await;
        // Whatever came of it: a thread left waiting would hold up the end.
        drop(done);
        let made = answer.expect("it answers while the thread is at work");
        assert_eq!(made.unwrap().unwrap(), None);
    }

    /// Loaded and settled, and only waiting for its turn to run.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stop_that_comes_when_the_lab_has_just_been_loaded_still_ends_the_start() {
        let (app, lab) = running_empty_lab().await;
        let id = lab.id.clone();
        app.rpc("labs.stop", json!({ "id": id })).await.unwrap();

        let state = app.state::<LabsState>();
        let lock = state.record_lock(&id);
        let held = lock.lock();
        let start = std::thread::spawn({
            let (app, id, here) = (app.clone(), id.clone(), tokio::runtime::Handle::current());
            move || here.block_on(app.rpc("labs.start", json!({ "id": id })))
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !starting(&app, &id) {
            assert!(std::time::Instant::now() < deadline, "it never began");
            std::thread::sleep(Duration::from_millis(1));
        }
        // An empty lab is loaded in far less. Were it not, the start would be
        // ended while it loads, which is as right.
        std::thread::sleep(Duration::from_millis(200));
        assert!(end_loading(&state, &id));
        drop(held);

        assert_eq!(start.join().unwrap().unwrap_err().code, "cancelled");
        assert!(running(&app, &id).is_none());
        assert!(!starting(&app, &id));
    }

    #[tokio::test]
    async fn a_writing_that_comes_after_the_stop_leaves_the_stopped_lab_as_it_is() {
        let (app, lab) = running_empty_lab().await;
        app.rpc("labs.stop", json!({ "id": lab.id })).await.unwrap();
        add_node(&app, &lab.id, "SW1").await;
        // The ticker was waiting for its turn when the lab was stopped.
        save_spec(&app, &lab).unwrap();
        assert_eq!(kept(&app, &lab.id), ["SW1"]);

        // Nor does it reach into the lab once that runs again.
        app.rpc("labs.start", json!({ "id": lab.id }))
            .await
            .unwrap();
        save_spec(&app, &lab).unwrap();
        assert_eq!(kept(&app, &lab.id), ["SW1"]);
    }

    fn seqs(events: &serde_json::Value) -> Vec<u64> {
        events
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["seq"].as_u64().unwrap())
            .collect()
    }

    /// Every `labs.packets` event for `lab` until `last` has been published.
    async fn published_until(
        events: &mut tokio::sync::broadcast::Receiver<nocturne_app::Event>,
        lab: &str,
        last: u64,
    ) -> Vec<u64> {
        let mut published = Vec::new();
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        while !published.contains(&last) {
            match tokio::time::timeout_at(deadline, events.recv()).await {
                Ok(Ok(event))
                    if event.topic == "labs.packets" && event.payload["lab_id"] == lab =>
                {
                    published.extend(seqs(&event.payload["events"]));
                }
                Ok(Ok(_)) => {}
                other => panic!("seq {last} was never published, only {published:?}: {other:?}"),
            }
        }
        published
    }

    #[tokio::test]
    async fn capture_carries_on_across_the_sequence_number_wrap() {
        let (app, lab) = running_empty_lab().await;
        let mut events = app.subscribe();
        // The simulator numbers captured events with a u32 that wraps; this
        // lab is about to pass it.
        let max = u64::from(u32::MAX);
        lab.record_packets((u32::MAX - 2..=u32::MAX).map(captured).collect());
        let before = published_until(&mut events, &lab.id, max).await;
        assert_eq!(before, vec![max - 2, max - 1, max]);

        lab.record_packets((0..=2).map(captured).collect());
        let after = published_until(&mut events, &lab.id, 2).await;
        assert_eq!(
            after,
            vec![0, 1, 2],
            "the events after the wrap are published, each once"
        );

        // Polling carries on across the wrap as well.
        let page = app
            .rpc(
                "labs.packets",
                json!({"lab_id": lab.id, "after_seq": u32::MAX - 1}),
            )
            .await
            .unwrap();
        assert_eq!(seqs(&page["events"]), vec![max, 0, 1, 2]);
        let next = page["next_seq"].clone();
        lab.record_packets(vec![captured(3)]);
        let page = app
            .rpc("labs.packets", json!({"lab_id": lab.id, "after_seq": next}))
            .await
            .unwrap();
        assert_eq!(seqs(&page["events"]), vec![3]);
        // Asked for everything, the buffer comes oldest first.
        let all = app
            .rpc("labs.packets", json!({ "lab_id": lab.id }))
            .await
            .unwrap();
        assert_eq!(
            seqs(&all["events"]),
            vec![max - 2, max - 1, max, 0, 1, 2, 3]
        );
    }

    #[tokio::test]
    async fn polling_from_the_next_seq_it_was_given_misses_nothing() {
        let (app, lab) = running_empty_lab().await;
        lab.record_packets((1..=3).map(captured).collect());
        let first = app
            .rpc("labs.packets", json!({"lab_id": lab.id, "limit": 2}))
            .await
            .unwrap();
        assert_eq!(seqs(&first["events"]), vec![1, 2]);
        // `next_seq` is what to pass as `after_seq` next time.
        let second = app
            .rpc(
                "labs.packets",
                json!({"lab_id": lab.id, "after_seq": first["next_seq"]}),
            )
            .await
            .unwrap();
        assert_eq!(seqs(&second["events"]), vec![3]);
        let third = app
            .rpc(
                "labs.packets",
                json!({"lab_id": lab.id, "after_seq": second["next_seq"]}),
            )
            .await
            .unwrap();
        assert_eq!(seqs(&third["events"]), Vec::<u64>::new());
        lab.record_packets(vec![captured(4)]);
        let fourth = app
            .rpc(
                "labs.packets",
                json!({"lab_id": lab.id, "after_seq": third["next_seq"]}),
            )
            .await
            .unwrap();
        assert_eq!(seqs(&fourth["events"]), vec![4]);
    }

    #[tokio::test]
    async fn carrying_on_from_a_published_batch_misses_nothing() {
        let (app, lab) = running_empty_lab().await;
        let mut events = app.subscribe();
        lab.record_packets((1..=3).map(captured).collect());
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
        let batch = loop {
            match tokio::time::timeout_at(deadline, events.recv()).await {
                Ok(Ok(event))
                    if event.topic == "labs.packets"
                        && event.payload["lab_id"] == lab.id.as_str() =>
                {
                    break event.payload;
                }
                Ok(Ok(_)) => {}
                other => panic!("no labs.packets batch was published: {other:?}"),
            }
        };
        assert_eq!(seqs(&batch["events"]), vec![1, 2, 3]);
        // A client that saw the batch polls on from the `next_seq` it carried.
        lab.record_packets(vec![captured(4)]);
        let page = app
            .rpc(
                "labs.packets",
                json!({"lab_id": lab.id, "after_seq": batch["next_seq"]}),
            )
            .await
            .unwrap();
        assert_eq!(seqs(&page["events"]), vec![4]);
    }

    #[tokio::test]
    async fn a_reset_gives_up_while_settling_once_the_lab_is_stopped() {
        // A lab with no node has nothing to power-cycle, so this is the
        // settle's own giving up: on a large lab the settle is where nearly
        // all of a reset's minutes go.
        let (app, lab) = running_empty_lab().await;
        let clock = lab.with(|sim| sim.now()).unwrap();
        lab.close("the lab was stopped");
        let err = reset(&app, &lab, "Capture")
            .await
            .expect_err("a stopped lab is not settled for nobody");
        assert_eq!(err.code, "conflict", "{err:?}");
        assert!(
            err.message.contains("was not reset: the lab was stopped"),
            "{err:?}"
        );
        assert_eq!(lab.with(|sim| sim.now()).unwrap(), clock, "not one slice");
    }

    #[test]
    fn settling_a_slice_at_a_time_ends_where_one_long_settle_does() {
        // The campus converges spanning tree, OSPF, HSRP and DHCP: loaded,
        // then with every node rebooted, as a reset does. Each round lets
        // the lab run a little first, so that the network goes quiet at a
        // different point of a slice each time: a slice that is not the
        // simulator's own settling step stops somewhere else in some of them.
        let loaded = Lab::from_spec(&nocturne_netsim::demo_campus()).unwrap();
        let never = CancellationToken::new();
        for run_first_us in [0, 40_000, 90_000, 130_000, 170_000, 210_000] {
            let mut whole = loaded.clone();
            whole.advance(run_first_us);
            let mut sliced = whole.clone();
            let mut consoles = Vec::new();
            for reboot in [false, true] {
                if reboot {
                    whole.advance(run_first_us);
                    sliced.advance(run_first_us);
                    // A console open on every device through the reset.
                    for node in configured_nodes(&whole) {
                        let console = whole.console_open(node).unwrap();
                        assert_eq!(sliced.console_open(node).unwrap(), console);
                        consoles.push(console);
                    }
                    assert!(reboot_every_node(&mut whole, &never));
                    assert!(reboot_every_node(&mut sliced, &never));
                }
                let from = whole.now();
                whole.settle(60_000_000);
                assert!(settle(&mut sliced, 60_000_000, &never));
                assert!(
                    whole.now() - from < 60_000_000,
                    "the campus goes quiet before the deadline, so the slices must stop where it does"
                );
                let round = format!("{run_first_us} µs first, rebooted: {reboot}");
                assert_eq!(sliced.now(), whole.now(), "{round}");
                assert_eq!(sliced.snapshot(), whole.snapshot(), "{round}");
                assert_eq!(sliced.take_events(), whole.take_events(), "{round}");
                // A console prints what it was told after every slice, as a
                // device prints log messages as they come, rather than all of
                // them at the end: the same lines, only grouped differently.
                let lines = |output: Vec<u8>| -> Vec<String> {
                    String::from_utf8_lossy(&output)
                        .split("\r\n")
                        .filter(|line| !line.is_empty())
                        .map(str::to_string)
                        .collect()
                };
                for &console in &consoles {
                    assert_eq!(
                        lines(sliced.console_output(console)),
                        lines(whole.console_output(console)),
                        "{round}: console {console}"
                    );
                }
            }
        }

        // Told to stop, it gives up before the next slice.
        let mut stopping = loaded.clone();
        let stopped = CancellationToken::new();
        stopped.cancel();
        let before = stopping.now();
        assert!(!reboot_every_node(&mut stopping, &stopped));
        assert!(!settle(&mut stopping, 60_000_000, &stopped));
        assert_eq!(stopping.now(), before);
    }

    #[tokio::test]
    async fn a_line_from_a_node_without_a_device_is_kept_unattributed() {
        let (app, calls) = app_with_pipeline();
        deliver_syslog(&app, "lab-1", 42, vec![(None, lines(2))]).await;
        // The pipeline takes lines for a device only, so it was not asked.
        assert!(calls.lock().unwrap().is_empty());
        let entries = stored(&app);
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.device_id.is_none()));
        assert!(
            entries
                .iter()
                .all(|entry| entry.body.as_ref().unwrap()["lab_id"] == "lab-1")
        );
    }
}
