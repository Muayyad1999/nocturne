//! Keeping the tables of devices with an SNMP agent fresh.
//!
//! "Which port is this camera on" is asked when the camera is dark, and by
//! then its switch may have forgotten it. So the answer has to be there
//! before the question, and the tables are read round after round without
//! anybody asking.
//!
//! The reading is the core's ([`collect::run_within`]), under the same rules
//! as a collection somebody starts by hand. What is decided here is when:
//!
//! * Every device has its turn once a round. None is read twice at once, and
//!   no more than [`AT_ONCE`] are read together — beside the polls and not
//!   among them, so that a long table keeps no poll waiting.
//! * The turns lie in the first part of a round ([`TURNS`]). Whatever draws
//!   the network from these tables does its work again once they have
//!   settled, and reads spread over the whole round would never let them.
//! * A device that is down is not asked before it is back, and then at once.
//! * What keeps failing is asked for at the slower pace, and a device that
//!   turned a login away is not logged in to at every round: a password that
//!   was changed on two hundred switches must not have its account locked by
//!   the program that was not told. Until it is tried again, the agent brings
//!   what is the command line's ([`Line::Never`]).
//! * Nobody is logged in to at all unless somebody asked for it
//!   (`tables_over_cli`). Then the agent brings every kind it can
//!   ([`Line::Unwanted`]).

use std::sync::Arc;
use std::time::Duration;

use nocturne_app::collect::{self, Failure, Line, Reach};
use nocturne_app::model::Device;
use nocturne_app::snmp::waits_for_the_vault;
use nocturne_app::{App, AppError, inventory};
use nocturne_drivers::model::Kind;
use tokio::sync::Semaphore;

use crate::scheduler::jitter;
use crate::settings::MonitorSettings;
use crate::state::MonitorState;

/// Read once every `tables_interval_s`: what changes when somebody plugs
/// something in or walks off with it. Whether a port still gives power is
/// the next question after which port a dark camera is on, and is a page or
/// two to read; whether its link is up is what every map draws.
const OFTEN: [Kind; 5] = [
    Kind::MacTable,
    Kind::Arp,
    Kind::Interfaces,
    Kind::Poe,
    Kind::PoeBudget,
];
/// Read once every `tables_slow_interval_s`: what changes when somebody
/// configures the device, puts a cable elsewhere or puts another part in.
/// Routes change by themselves, but nobody looks for a host by them, and a
/// table of ten thousand is a minute's work for a small agent.
const SELDOM: [Kind; 5] = [
    Kind::Neighbors,
    Kind::Vlans,
    Kind::Facts,
    Kind::Inventory,
    Kind::Routes,
];

/// The most devices whose tables are read at the same time. A read is mostly
/// waiting for the device, some seconds of it; eight at a time get through
/// two hundred switches in a minute or two.
pub const AT_ONCE: u32 = 8;
/// One in how many parts of a round the turns lie in.
const TURNS: i64 = 3;
/// How long a command-line session for the tables waits for another one on
/// the device to finish. There is another round.
const SESSION_WAIT: Duration = Duration::from_secs(5);
/// A kind that has failed this often in a row is asked for at the slower
/// pace until it works again, and so is a command line.
const FAILING: u32 = 3;
/// A credential that has been turned away this often in a row, by whichever
/// devices, is left alone for the slower interval. Where one account opens
/// every switch, five wrong passwords are often all it takes to lock it.
const TURNED_AWAY: u32 = 3;

/// When a device's tables were last read, all as readings of
/// [`Clock::monotonic_ms`](crate::clock::Clock::monotonic_ms).
#[derive(Clone, Copy, Debug, Default)]
pub struct TablesRuntime {
    /// When the last read began, and the last that had [`SELDOM`] in it.
    last: Option<i64>,
    last_slow: Option<i64>,
    /// When its command line was last asked for tables, how often it has
    /// failed since it last worked, and when it was last given up for a
    /// while: at a login that was turned away, or after [`FAILING`] tries.
    last_line: Option<i64>,
    failed: u32,
    given_up: Option<i64>,
    /// What kept its tables from being read may be over: in the next turn
    /// the kinds that keep failing are asked for as well.
    mended: bool,
}

/// How a credential has fared since it last let somebody in.
#[derive(Clone, Copy, Debug, Default)]
pub struct Refusals {
    in_a_row: u32,
    at: i64,
}

/// One device's turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Turn {
    /// The kinds of [`SELDOM`] as well.
    slow: bool,
    /// Also what has failed so often that it waits for the slower pace.
    failing: bool,
    /// What becomes of the kinds that are the command line's.
    line: Line,
}

/// When a device's turn is in the round that `now` falls in. Rounds are the
/// same for all devices.
fn turn_at(device_id: &str, interval_ms: i64, now: i64) -> i64 {
    now - now.rem_euclid(interval_ms) + jitter(device_id, interval_ms / TURNS)
}

fn ms(seconds: u32) -> i64 {
    i64::from(seconds) * 1_000
}

impl TablesRuntime {
    /// The device's turn, if it has come and has not been taken.
    fn turn(&self, device_id: &str, settings: &MonitorSettings, now: i64) -> Option<Turn> {
        let interval = ms(settings.tables_interval_s);
        let at = turn_at(device_id, interval, now);
        if now < at || self.last.is_some_and(|last| last >= at) {
            return None;
        }
        // Something slower comes along with the turn nearest to its time,
        // which a device's turns are not exactly on.
        let due = |last: Option<i64>, every: i64| {
            last.is_none_or(|last| now - last >= every - interval / 2)
        };
        let slow = ms(settings.tables_slow_interval_s);
        let line = if !settings.tables_over_cli {
            Line::Unwanted
        } else if self.given_up.is_some_and(|at| now - at < slow) {
            Line::Never
        } else if due(self.last_line, ms(settings.cli_interval_s)) {
            Line::Within(SESSION_WAIT)
        } else {
            Line::NotNow
        };
        let slow = due(self.last_slow, slow);
        Some(Turn {
            slow,
            failing: slow || self.mended,
            line,
        })
    }

    fn begin(&mut self, turn: Turn, now: i64) {
        self.last = Some(now);
        self.mended = false;
        if turn.slow {
            self.last_slow = Some(now);
        }
        if turn.line.is_tried() {
            self.last_line = Some(now);
        }
    }

    /// The turn `before` was followed by was not taken after all, and is
    /// still the device's.
    fn hand_back(&mut self, before: TablesRuntime) {
        *self = TablesRuntime {
            failed: self.failed,
            given_up: self.given_up,
            mended: self.mended || before.mended,
            ..before
        };
    }

    /// The agent answers again, or is asked with something else now.
    pub fn mend(&mut self) {
        self.mended = true;
    }

    /// The command line was asked at `now`, and this is what came of it:
    /// `None` when it worked.
    fn asked(&mut self, now: i64, refusal: Option<&AppError>) {
        let Some(err) = refusal else {
            self.failed = 0;
            self.given_up = None;
            return;
        };
        self.failed = self.failed.saturating_add(1);
        // A login that is turned away counts towards locking the account,
        // and is not tried three times. A device that did not answer in time
        // may well do so in the next round.
        if is_turned_down(err) || self.failed >= FAILING {
            self.given_up = Some(now);
        }
    }
}

/// Whether the device took the login and said no.
fn is_turned_down(err: &AppError) -> bool {
    matches!(err.code, "auth" | "unauthorized")
}

/// Start a read of every device whose turn it is.
pub fn start_due(
    app: &App,
    state: &Arc<MonitorState>,
    settings: &MonitorSettings,
    devices: &[Device],
    gate: &Arc<Semaphore>,
    now: i64,
) {
    if !may_read(settings) {
        return;
    }
    for device in devices {
        // A lab's devices have no agent.
        if !device.monitor.snmp || device.lab.is_some() {
            continue;
        }
        let turn = {
            let mut runtime = state.runtime.lock();
            if runtime.tables_in_flight.contains(&device.id) {
                continue;
            }
            let entry = runtime.devices.entry(device.id.clone()).or_default();
            if entry.down {
                continue;
            }
            entry.tables.turn(&device.id, settings, now)
        };
        // Its turn stays its turn until the vault has been opened.
        let Some(mut turn) = turn.filter(|_| !waits_for_the_vault(app, device)) else {
            continue;
        };
        let before = {
            let mut runtime = state.runtime.lock();
            let entry = runtime.devices.entry(device.id.clone()).or_default();
            let before = entry.tables;
            entry.tables.begin(turn, now);
            runtime.tables_in_flight.insert(device.id.clone());
            before
        };
        let (app, state, gate) = (app.clone(), state.clone(), gate.clone());
        let device_id = device.id.clone();
        let slow = ms(settings.tables_slow_interval_s);
        tokio::spawn(async move {
            let _permit = gate.acquire_owned().await;
            // Behind a few slow switches the wait can be minutes, in which
            // somebody may have said that this is not to be read, or the
            // device may have gone down with the rest of its building.
            if !is_still_due(&app, &state, &device_id) {
                let mut runtime = state.runtime.lock();
                if let Some(entry) = runtime.devices.get_mut(&device_id) {
                    entry.tables.hand_back(before);
                }
                runtime.tables_in_flight.remove(&device_id);
                return;
            }
            // Asked here and not when the turn came: the devices before this
            // one may have shown what the credential is worth.
            if turn.line.is_tried() && is_turned_away(&app, &state, &device_id, slow) {
                turn.line = Line::Never;
            }
            read(&app, &state, &device_id, turn).await;
            state.runtime.lock().tables_in_flight.remove(&device_id);
        });
    }
}

/// Whether tables are to be read at all.
fn may_read(settings: &MonitorSettings) -> bool {
    settings.enabled && settings.tables_enabled
}

/// Whether a device whose turn came a while ago is still to be read.
fn is_still_due(app: &App, state: &MonitorState, device_id: &str) -> bool {
    let down = state
        .runtime
        .lock()
        .devices
        .get(device_id)
        .is_none_or(|device| device.down);
    !down
        && may_read(&MonitorSettings::load(app))
        && inventory::get(app, device_id).is_ok_and(|device| {
            device.monitor.enabled && device.monitor.snmp && !waits_for_the_vault(app, &device)
        })
}

/// The kinds to ask for in a turn, with what has failed so far.
fn kinds_of(turn: Turn, failures: &[Failure]) -> Vec<Kind> {
    let mut kinds = OFTEN.to_vec();
    if turn.slow {
        kinds.extend(SELDOM);
    }
    if !turn.failing {
        // The agent's failures alone. How often a command line that fails is
        // tried is its own matter ([`TablesRuntime::asked`]), and the agent
        // can bring what it does not.
        kinds.retain(|kind| {
            !failures.iter().any(|failure| {
                failure.kind == *kind && failure.source == "snmp" && failure.attempts >= FAILING
            })
        });
    }
    kinds
}

async fn read(app: &App, state: &MonitorState, device_id: &str, turn: Turn) {
    let failures = collect::failures(app, Some(device_id), None).unwrap_or_default();
    let kinds = kinds_of(turn, &failures);
    if kinds.is_empty() {
        return;
    }
    let reach = Reach {
        line: turn.line,
        unattended: true,
    };
    match collect::run_within(app, device_id, &kinds, reach).await {
        Ok(collected) => {
            if let Some(line) = collected.line {
                note_login(app, state, device_id, line.err());
            }
        }
        Err(err) => {
            tracing::debug!(device = %device_id, %err, "the tables of a device could not be read");
        }
    }
}

/// Remember what came of a login: `None` when it worked.
fn note_login(app: &App, state: &MonitorState, device_id: &str, refusal: Option<AppError>) {
    // Nocturne's own reason, not the device's: it was not spoken to.
    let not_asked = |err: &AppError| {
        err.is_vault_locked() || err.details.as_ref().is_some_and(|it| it["busy"] == true)
    };
    if refusal.as_ref().is_some_and(not_asked) {
        return;
    }
    let now = state.monotonic();
    state.device(device_id, |runtime| {
        runtime.tables.asked(now, refusal.as_ref());
    });
    let Some(credential) = credential_of(app, device_id) else {
        return;
    };
    let mut runtime = state.runtime.lock();
    match refusal {
        None => {
            runtime.logins.remove(&credential);
        }
        Some(err) if is_turned_down(&err) => {
            let refusals = runtime.logins.entry(credential).or_default();
            refusals.in_a_row += 1;
            refusals.at = now;
        }
        // The device was not there, or closed to everybody: that says
        // nothing about the credential.
        Some(_) => {}
    }
}

/// Whether the credential of a device has just been turned away so often
/// that it is not to be tried again yet.
fn is_turned_away(app: &App, state: &MonitorState, device_id: &str, slow: i64) -> bool {
    let Some(credential) = credential_of(app, device_id) else {
        return false;
    };
    let now = state.monotonic();
    state
        .runtime
        .lock()
        .logins
        .get(&credential)
        .is_some_and(|refusals| refusals.in_a_row >= TURNED_AWAY && now - refusals.at < slow)
}

fn credential_of(app: &App, device_id: &str) -> Option<String> {
    inventory::get(app, device_id).ok()?.credential_id
}

/// Somebody changed a credential or a device, or opened the vault: whatever
/// was turned away may be let in now, and whoever did not answer may answer.
pub fn forget_refusals(state: &MonitorState) {
    let mut runtime = state.runtime.lock();
    runtime.logins.clear();
    for device in runtime.devices.values_mut() {
        device.tables.asked(0, None);
        device.tables.mend();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::{AgentData, Harness};

    /// With the command line in it, which somebody has to ask for.
    fn settings() -> MonitorSettings {
        MonitorSettings {
            tables_over_cli: true,
            ..MonitorSettings::default()
        }
    }

    /// The turns a device takes when it is looked at every second.
    fn turns(settings: &MonitorSettings, seconds: i64) -> Vec<(i64, Turn)> {
        let mut runtime = TablesRuntime::default();
        let mut taken = Vec::new();
        for now in (0..seconds).map(|second| second * 1_000) {
            if let Some(turn) = runtime.turn("a device", settings, now) {
                runtime.begin(turn, now);
                taken.push((now, turn));
            }
        }
        taken
    }

    #[test]
    fn a_device_has_one_turn_a_round_at_the_same_place_in_each() {
        let taken = turns(&settings(), 3_600);
        assert_eq!(taken.len(), 12, "twelve times five minutes: {taken:?}");
        for pair in taken.windows(2) {
            assert_eq!(pair[1].0 - pair[0].0, 300_000);
        }
        // In the first third of the round, so that the rest of it is quiet.
        assert!(taken[0].0 < 101_000, "{taken:?}");
    }

    #[test]
    fn the_turns_of_many_devices_are_spread_and_none_is_late_in_the_round() {
        let mut places = std::collections::BTreeSet::new();
        for index in 0..200 {
            let at = turn_at(&format!("device{index}"), 300_000, 7_200_123);
            let place = at - 7_200_000;
            assert!((0..100_000).contains(&place), "{place}");
            places.insert(place / 1_000);
        }
        assert!(places.len() > 60, "only {} seconds used", places.len());
    }

    #[test]
    fn a_device_that_is_new_in_the_middle_of_a_round_need_not_wait_for_the_next() {
        let runtime = TablesRuntime::default();
        let turn = runtime.turn("a device", &settings(), 7_200_000 + 250_000);
        assert!(turn.is_some_and(|turn| turn.slow && turn.line.is_tried()));
    }

    #[test]
    fn what_is_read_seldom_comes_along_once_in_its_interval() {
        let taken = turns(&settings(), 3 * 3_600);
        let slow: Vec<i64> = taken
            .iter()
            .filter(|(_, turn)| turn.slow)
            .map(|(at, _)| *at)
            .collect();
        assert_eq!(slow.len(), 3, "{slow:?}");
        assert_eq!(slow[1] - slow[0], 3_600_000);
        assert_eq!(slow[2] - slow[1], 3_600_000);
    }

    #[test]
    fn the_command_line_has_a_cadence_of_its_own_and_can_be_left_out() {
        let seldom = MonitorSettings {
            cli_interval_s: 900,
            ..settings()
        };
        let line: Vec<Line> = turns(&seldom, 1_800)
            .iter()
            .map(|(_, turn)| turn.line)
            .collect();
        let (due, not_yet) = (Line::Within(SESSION_WAIT), Line::NotNow);
        assert_eq!(line, [due, not_yet, not_yet, due, not_yet, not_yet]);
        let ways = turns(&MonitorSettings::default(), 3_600);
        assert_eq!(ways.len(), 12);
        assert!(ways.iter().all(|(_, turn)| turn.line == Line::Unwanted));
    }

    /// The rounds in which a device is logged in to and those in which its
    /// command line is given up, when it fails in the way of `code` from the
    /// first time on.
    fn rounds_of(code: &'static str, hours: i64) -> (Vec<usize>, Vec<usize>) {
        let mut runtime = TablesRuntime::default();
        let (mut tried, mut given_up, mut round) = (Vec::new(), Vec::new(), 0);
        for now in (0..hours * 3_600).map(|second| second * 1_000) {
            let Some(turn) = runtime.turn("a device", &settings(), now) else {
                continue;
            };
            runtime.begin(turn, now);
            match turn.line {
                Line::Within(_) => {
                    tried.push(round);
                    runtime.asked(now, Some(&AppError::new(code, "not today")));
                }
                Line::Never => given_up.push(round),
                Line::NotNow | Line::Unwanted => {
                    panic!("a line that is due is tried or given up")
                }
            }
            round += 1;
        }
        (tried, given_up)
    }

    #[test]
    fn a_device_that_let_nobody_in_is_not_logged_in_to_at_every_round() {
        let (tried, given_up) = rounds_of("auth", 2);
        assert_eq!(tried, [0, 12], "once in the slower interval");
        assert_eq!(given_up.len(), 22, "the agent brings its kinds meanwhile");
        // One that only did not answer in time may do so in the next round,
        // and one that never does is not kept waiting for either.
        let (tried, _) = rounds_of("connect_timeout", 2);
        assert_eq!(tried, [0, 1, 2, 14]);
        // Having been let in counts from the beginning again.
        let mut runtime = TablesRuntime::default();
        let slow = AppError::new("connect_timeout", "not today");
        for outcome in [Some(&slow), Some(&slow), None, Some(&slow), Some(&slow)] {
            runtime.asked(1, outcome);
        }
        assert_eq!((runtime.failed, runtime.given_up), (2, None));
    }

    #[test]
    fn a_kind_rests_when_the_agent_keeps_failing_and_not_when_the_command_line_does() {
        let failure = |kind, source: &str, attempts| Failure {
            device_id: "a device".into(),
            kind,
            source: source.into(),
            at: 0,
            since: 0,
            attempts,
            message: "not today".into(),
            last_good_at: None,
        };
        let failures = [
            // The agent could bring this one, and after a while does.
            failure(Kind::MacTable, "cli", 9),
            failure(Kind::Arp, "snmp", FAILING),
            failure(Kind::Poe, "snmp", FAILING - 1),
        ];
        let mut runtime = TablesRuntime::default();
        runtime.begin(
            runtime.turn("a device", &settings(), 299_000).unwrap(),
            299_000,
        );
        let turn = runtime.turn("a device", &settings(), 599_000).unwrap();
        assert!(!turn.slow);
        assert_eq!(
            kinds_of(turn, &failures),
            [Kind::MacTable, Kind::Interfaces, Kind::Poe, Kind::PoeBudget]
        );
        // Somebody has changed something: everything may work again.
        runtime.mend();
        let turn = runtime.turn("a device", &settings(), 599_000).unwrap();
        assert_eq!(kinds_of(turn, &failures), OFTEN);
        runtime.begin(turn, 599_000);
        let next = runtime.turn("a device", &settings(), 899_000).unwrap();
        assert!(!next.failing, "once");
    }

    #[tokio::test]
    async fn an_agent_that_misses_every_other_poll_has_not_come_back() {
        let harness = Harness::new().await;
        harness.with_snmp_credential("public").await;
        let id = harness
            .snmp_device("SW1", "10.0.0.1", AgentData::default())
            .await;
        let state = harness.app.state::<MonitorState>();
        let answers = |answers: bool| {
            harness.snmp.edit("10.0.0.1:161", |agent| {
                agent.fail = (!answers).then(|| "request timed out".to_string());
            });
        };
        let mended = || state.device(&id, |runtime| runtime.tables.mended);
        for _ in 0..6 {
            for well in [false, true] {
                answers(well);
                harness.poll(&id).await;
            }
            assert!(!mended(), "what it keeps failing at is left to rest");
        }
        // Silent for as long as it takes to call a device down, it was away.
        for well in [false, false, true] {
            assert!(!mended());
            answers(well);
            harness.poll(&id).await;
        }
        assert!(mended());
        // Where one lost poll is an outage, it still takes more than one.
        harness
            .rpc(
                "settings.set",
                json!({"section": "monitoring", "value": {"down_after": 1}}),
            )
            .await;
        state.device(&id, |runtime| runtime.tables.mended = false);
        for well in [false, true] {
            answers(well);
            harness.poll(&id).await;
        }
        assert!(!mended());
    }

    #[tokio::test]
    async fn a_password_nobody_accepts_is_not_tried_on_every_switch() {
        let harness = Harness::new().await;
        let (app, state) = (&harness.app, harness.app.state::<MonitorState>());
        let on = |credential: &str| json!({"transport": "ssh", "credential_id": credential});
        let shared = harness.credential_id.clone();
        let mut ids = Vec::new();
        for index in 0..4 {
            let name = format!("SW{index}");
            let address = format!("10.0.0.{index}");
            ids.push(harness.device(&name, &address, on(&shared)).await);
        }
        let own = harness
            .rpc(
                "credentials.create",
                json!({"name": "another", "username": "admin", "password": "pw"}),
            )
            .await["id"]
            .as_str()
            .unwrap()
            .to_string();
        let other = harness.device("SW9", "10.0.0.9", on(&own)).await;
        let slow = ms(settings().tables_slow_interval_s);
        let left_alone = |id: &str| is_turned_away(app, &state, id, slow);
        let refusal = |code: &'static str| Some(AppError::new(code, "not today"));

        // A switch that is not there, and one that is busy with something of
        // Nocturne's own, say nothing about the password. Nor does one that
        // waits for the vault.
        note_login(app, &state, &ids[0], refusal("connect_timeout"));
        note_login(app, &state, &ids[1], refusal("refused"));
        let busy = AppError::unavailable("busy").with_details(json!({"busy": true}));
        note_login(app, &state, &ids[2], Some(busy));
        for id in &ids[..3] {
            note_login(app, &state, id, Some(AppError::vault_locked()));
        }
        assert!(!left_alone(&ids[3]));
        assert!(
            state.device(&ids[2], |runtime| runtime.tables.failed == 0),
            "and the busy one is asked again in the next round"
        );
        // Two that turn it away may be two that are set up wrongly.
        note_login(app, &state, &ids[0], refusal("auth"));
        note_login(app, &state, &ids[1], refusal("unauthorized"));
        assert!(!left_alone(&ids[3]));
        // One that takes it says that it is right.
        note_login(app, &state, &ids[2], None);
        note_login(app, &state, &ids[0], refusal("auth"));
        note_login(app, &state, &ids[1], refusal("auth"));
        assert!(!left_alone(&ids[3]));
        note_login(app, &state, &ids[2], refusal("auth"));
        assert!(left_alone(&ids[3]), "a switch it was never tried on");
        assert!(!left_alone(&other), "which has nothing to do with it");

        forget_refusals(&state);
        assert!(!left_alone(&ids[3]), "somebody has changed the password");
        assert!(state.device(&ids[0], |runtime| runtime.tables.mended));
        assert!(state.device(&ids[0], |runtime| runtime.tables.given_up.is_none()));
    }
}
