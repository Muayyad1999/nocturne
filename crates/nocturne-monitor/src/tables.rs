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
//!   the program that was not told.

use std::sync::Arc;
use std::time::Duration;

use nocturne_app::collect::{self, Reach};
use nocturne_app::model::Device;
use nocturne_app::{App, AppError, inventory};
use nocturne_drivers::model::Kind;
use tokio::sync::Semaphore;

use crate::scheduler::jitter;
use crate::settings::MonitorSettings;
use crate::state::MonitorState;

/// Read once every `tables_interval_s`: what changes when somebody plugs
/// something in or walks off with it. Whether a port still gives power is
/// the next question after which port a dark camera is on, and is a page or
/// two to read.
const OFTEN: [Kind; 4] = [Kind::MacTable, Kind::Arp, Kind::Poe, Kind::PoeBudget];
/// Read once every `tables_slow_interval_s`: what changes when somebody
/// configures the device or puts a cable elsewhere.
const SELDOM: [Kind; 1] = [Kind::Neighbors];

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
/// pace until it works again.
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
    /// When its command line was last asked for tables, and when it last
    /// let nobody in.
    last_line: Option<i64>,
    refused: Option<i64>,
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
    /// Whether the command line may be used for the kinds that are its.
    line: bool,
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
        Some(Turn {
            slow: due(self.last_slow, slow),
            line: settings.tables_over_cli
                && due(self.last_line, ms(settings.cli_interval_s))
                && self.refused.is_none_or(|at| now - at >= slow),
        })
    }

    fn begin(&mut self, turn: Turn, now: i64) {
        self.last = Some(now);
        if turn.slow {
            self.last_slow = Some(now);
        }
        if turn.line {
            self.last_line = Some(now);
        }
    }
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
    if !settings.tables_enabled {
        return;
    }
    for device in devices {
        // A lab's devices have no agent.
        if !device.monitor.snmp || device.lab.is_some() {
            continue;
        }
        let mut turn = {
            let mut runtime = state.runtime.lock();
            if runtime.tables_in_flight.contains(&device.id) {
                continue;
            }
            let entry = runtime.devices.entry(device.id.clone()).or_default();
            if entry.down {
                continue;
            }
            let Some(turn) = entry.tables.turn(&device.id, settings, now) else {
                continue;
            };
            entry.tables.begin(turn, now);
            runtime.tables_in_flight.insert(device.id.clone());
            turn
        };
        let (app, state, gate) = (app.clone(), state.clone(), gate.clone());
        let device_id = device.id.clone();
        let slow = ms(settings.tables_slow_interval_s);
        tokio::spawn(async move {
            let _permit = gate.acquire_owned().await;
            // Asked here and not when the turn came: the devices before this
            // one may have shown what the credential is worth.
            turn.line = turn.line && !is_turned_away(&app, &state, &device_id, slow);
            read(&app, &state, &device_id, turn).await;
            state.runtime.lock().tables_in_flight.remove(&device_id);
        });
    }
}

async fn read(app: &App, state: &MonitorState, device_id: &str, turn: Turn) {
    let mut kinds = OFTEN.to_vec();
    if turn.slow {
        kinds.extend(SELDOM);
    } else {
        let failing = collect::failures(app, Some(device_id), None).unwrap_or_default();
        kinds.retain(|kind| {
            !failing
                .iter()
                .any(|failure| failure.kind == *kind && failure.attempts >= FAILING)
        });
    }
    if kinds.is_empty() {
        return;
    }
    let reach = Reach {
        cli: turn.line.then_some(SESSION_WAIT),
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
    let busy = |err: &AppError| err.details.as_ref().is_some_and(|it| it["busy"] == true);
    if refusal.as_ref().is_some_and(busy) {
        return;
    }
    let now = state.monotonic();
    state.device(device_id, |runtime| {
        runtime.tables.refused = refusal.is_some().then_some(now);
    });
    let Some(credential) = credential_of(app, device_id) else {
        return;
    };
    let mut runtime = state.runtime.lock();
    match refusal {
        None => {
            runtime.logins.remove(&credential);
        }
        Some(err) if matches!(err.code, "auth" | "unauthorized") => {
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
/// was turned away may be let in now.
pub fn forget_refusals(state: &MonitorState) {
    let mut runtime = state.runtime.lock();
    runtime.logins.clear();
    for device in runtime.devices.values_mut() {
        device.tables.refused = None;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::testing::Harness;

    fn settings() -> MonitorSettings {
        MonitorSettings::default()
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
        assert!(turn.is_some_and(|turn| turn.slow && turn.line));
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
        let line: Vec<bool> = turns(&seldom, 2_700)
            .iter()
            .map(|(_, turn)| turn.line)
            .collect();
        assert_eq!(
            line,
            [true, false, false, true, false, false, true, false, false]
        );
        let never = MonitorSettings {
            tables_over_cli: false,
            ..settings()
        };
        assert!(turns(&never, 3_600).iter().all(|(_, turn)| !turn.line));
    }

    #[test]
    fn a_device_that_let_nobody_in_is_not_logged_in_to_at_every_round() {
        let mut runtime = TablesRuntime {
            refused: Some(0),
            ..TablesRuntime::default()
        };
        let mut tries = Vec::new();
        for now in (0..7_200).map(|second| second * 1_000) {
            if let Some(turn) = runtime.turn("a device", &settings(), now) {
                runtime.begin(turn, now);
                if turn.line {
                    tries.push(now);
                    runtime.refused = Some(now);
                }
            }
        }
        assert_eq!(tries.len(), 1, "once in the slower interval: {tries:?}");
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
        // Nocturne's own, say nothing about the password.
        note_login(app, &state, &ids[0], refusal("connect_timeout"));
        note_login(app, &state, &ids[1], refusal("refused"));
        let busy = AppError::unavailable("busy").with_details(json!({"busy": true}));
        note_login(app, &state, &ids[2], Some(busy));
        assert!(
            state.device(&ids[2], |runtime| runtime.tables.refused.is_none()),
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
        assert!(state.device(&ids[0], |runtime| runtime.tables.refused.is_none()));
    }
}
