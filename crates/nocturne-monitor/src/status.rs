//! What the NOC screen asks for: `monitor.status`, `monitor.device` and
//! `monitor.interfaces`.

use nocturne_app::model::DeviceState;
use nocturne_app::{App, AppResult, Router, inventory};
use serde::Serialize;

use crate::db::collections;
use crate::held::Blind;
use crate::interfaces::{self, InterfaceQuery};
use crate::model::{Channel, DeviceHealth, DeviceRecord, IfStatus, Sources};
use crate::poll::{self, PollNowParams};
use crate::settings::MonitorSettings;
use crate::state::MonitorState;
use crate::{maintenance, snmp};

/// Something a person should look at, in the installation rather than on a
/// device: a credential that is not set, a channel that cannot be reached.
#[derive(Debug, Serialize)]
pub struct Problem {
    /// `vault_locked`, `unreachable`, `no_probe`, `snmp_credential`,
    /// `channel`, `ping_method`, `maintenance`, `interfaces`, `checks`,
    /// `checks_blind`.
    pub kind: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub enabled: bool,
    pub devices_monitored: u64,
    /// Polls started in the last minute.
    pub polls_per_min: u64,
    pub last_cycle_ms: u64,
    /// How echo requests are sent on this machine.
    pub ping_method: String,
    /// The service checks, counted by what they are saying. `cannot_run` is
    /// counted on its own: it is how much of this screen is guesswork.
    pub checks: crate::checks::store::Counts,
    pub problems: Vec<Problem>,
}

/// How many devices this installation is actually watching, and what is
/// stopping it watching the rest.
pub fn status(app: &App) -> AppResult<Status> {
    let state = app.state::<MonitorState>();
    let settings = MonitorSettings::load(app);
    let now = state.now();
    let devices = inventory::list(app, &inventory::DeviceFilter::default())?;

    let mut monitored = 0u64;
    let mut problems = Vec::new();
    // One problem for the one cause, before everything that follows from it
    // and in the place of a line for each device it is the cause for.
    if app.vault().is_locked() {
        let blind = Blind::of(app)?;
        if let Some(message) = blind.sentence() {
            problems.push(Problem {
                kind: "vault_locked",
                message,
                device_id: None,
                count: Some(blind.devices as u64),
            });
        }
    }
    let mut down: Vec<String> = Vec::new();
    for row in &devices {
        let device = &row.device;
        if !device.monitor.enabled {
            continue;
        }
        let plan = poll::plan(device);
        if !plan.any() {
            problems.push(Problem {
                kind: "no_probe",
                message: format!(
                    "`{}` is monitored but has nothing to probe it with: switch on ICMP or SNMP, or give it a transport",
                    device.name
                ),
                device_id: Some(device.id.clone()),
                count: None,
            });
            continue;
        }
        monitored += 1;
        if plan.snmp
            && let Err(err) = snmp::target(app, device)
            && !err.is_vault_locked()
        {
            problems.push(Problem {
                kind: "snmp_credential",
                message: err.message,
                device_id: Some(device.id.clone()),
                count: None,
            });
        }
        if let Ok(Some(record)) = app
            .store()
            .get::<DeviceRecord>(collections::DEVICES, &device.id)
            && record.down
        {
            down.push(device.name.clone());
        }
    }
    if !down.is_empty() {
        down.sort();
        let shown: Vec<&str> = down.iter().take(5).map(String::as_str).collect();
        problems.push(Problem {
            kind: "unreachable",
            message: format!(
                "{} not answering: {}{}",
                if down.len() == 1 {
                    "1 device is".to_string()
                } else {
                    format!("{} devices are", down.len())
                },
                shown.join(", "),
                if down.len() > shown.len() {
                    ", …"
                } else {
                    ""
                }
            ),
            device_id: None,
            count: Some(down.len() as u64),
        });
    }

    let interface_problems = interfaces::problem_count(app)?;
    if interface_problems > 0 {
        problems.push(Problem {
            kind: "interfaces",
            message: format!(
                "{interface_problems} interfaces are down, taking errors or close to full"
            ),
            device_id: None,
            count: Some(interface_problems),
        });
    }

    // A check nothing is running is counted as switched off, whatever it
    // last found: the same rule the scheduler runs them by.
    let unmonitored: std::collections::HashSet<&str> = devices
        .iter()
        .filter(|row| !row.device.monitor.enabled)
        .map(|row| row.device.id.as_str())
        .collect();
    let checks = crate::checks::store::counts(app, |device_id, enabled| {
        crate::checks::watched(&settings, !unmonitored.contains(device_id), enabled).is_ok()
    })?;
    if checks.down > 0 {
        problems.push(Problem {
            kind: "checks",
            message: format!(
                "{} service check{} not answering",
                checks.down,
                if checks.down == 1 { " is" } else { "s are" }
            ),
            device_id: None,
            count: Some(checks.down),
        });
    }
    // Said separately from `checks`, and never added to it: a check that
    // cannot run has not found an outage, it has stopped being able to look.
    // Hiding that among the failures is how a blind spot becomes a surprise.
    if checks.cannot_run > 0 {
        problems.push(Problem {
            kind: "checks_blind",
            message: format!(
                "{} service check{} cannot run, so nothing is known about what {} watch",
                checks.cannot_run,
                if checks.cannot_run == 1 { "" } else { "s" },
                if checks.cannot_run == 1 { "it" } else { "they" }
            ),
            device_id: None,
            count: Some(checks.cannot_run),
        });
    }

    for channel in app.store().list::<Channel>(collections::CHANNELS)? {
        if let Some(error) = channel.last_error.filter(|_| channel.enabled) {
            problems.push(Problem {
                kind: "channel",
                message: format!(
                    "The notification channel `{}` failed: {error}",
                    channel.name
                ),
                device_id: None,
                count: None,
            });
        }
    }

    let open = maintenance::open_now(app, now)?;
    if !open.is_empty() {
        problems.push(Problem {
            kind: "maintenance",
            message: format!(
                "{} maintenance window{} open: {}",
                open.len(),
                if open.len() == 1 { " is" } else { "s are" },
                open.iter()
                    .map(|window| window.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            device_id: None,
            count: Some(open.len() as u64),
        });
    }

    let ping_method = state.probe.method();
    if ping_method == "system_command" {
        problems.push(Problem {
            kind: "ping_method",
            message: ping_advice(cfg!(windows)).into(),
            device_id: None,
            count: None,
        });
    }

    let (polls_per_min, last_cycle_ms) = {
        let mut runtime = state.runtime.lock();
        let last = runtime.last_cycle_ms;
        (runtime.polls.per_minute(state.monotonic()), last)
    };
    Ok(Status {
        enabled: settings.enabled,
        devices_monitored: monitored,
        polls_per_min,
        last_cycle_ms,
        ping_method,
        checks,
        problems,
    })
}

#[derive(Debug, Serialize)]
pub struct DeviceView {
    pub state: DeviceState,
    pub health: DeviceHealth,
    pub interfaces: Vec<IfStatus>,
    /// The device's service checks and what each last found. Empty unless
    /// somebody added one: a device acquires no checks by itself.
    pub checks: Vec<crate::checks::model::ServiceCheckView>,
    pub sources: Sources,
    /// The damped verdict, which can differ from `state.reachable` only
    /// between a failed poll and the one that confirms it.
    pub down: bool,
    pub last_poll_at: Option<i64>,
    pub lab: bool,
}

/// What to do about a machine on which only the `ping` program is left to send an echo.
fn ping_advice(windows: bool) -> &'static str {
    if windows {
        "Windows refuses this process its echo call and raw sockets, so echoes go through the system's `ping` program: slower, and round-trip times are whole milliseconds. The call needs no administrator's rights, so look whether security software or a policy on this computer holds it back; started as an administrator, Nocturne can use raw sockets instead."
    } else {
        "ICMP sockets are not available to this process, so echoes go through the system `ping` program: slower, and round-trip times are less precise. On Linux, `sysctl -w net.ipv4.ping_group_range='0 2147483647'` fixes it."
    }
}

pub fn device_view(app: &App, device_id: &str) -> AppResult<DeviceView> {
    let device = inventory::get(app, device_id)?;
    let record: DeviceRecord = app
        .store()
        .get(collections::DEVICES, device_id)?
        .unwrap_or_else(|| DeviceRecord {
            device_id: device_id.to_string(),
            ..DeviceRecord::default()
        });
    Ok(DeviceView {
        state: inventory::state_of(app, device_id)?,
        health: record.health,
        interfaces: interfaces::of_device(app, device_id)?,
        checks: crate::checks::store::views(app, crate::checks::store::of_device(app, device_id)?),
        sources: record.sources,
        down: record.down,
        last_poll_at: record.last_poll_at,
        lab: device.lab.is_some(),
    })
}

#[derive(Debug, serde::Deserialize)]
pub struct DeviceParams {
    pub device_id: String,
}

pub fn register(router: &mut Router) {
    router.add(
        "monitor.status",
        |app: App, _: nocturne_app::NoParams| async move { status(&app) },
    );
    router.add(
        "monitor.device",
        |app: App, params: DeviceParams| async move { device_view(&app, &params.device_id) },
    );
    router.add(
        "monitor.interfaces",
        |app: App, params: InterfaceQuery| async move {
            if let Some(device_id) = &params.device_id {
                inventory::get(&app, device_id)?;
            }
            interfaces::query(&app, &params)
        },
    );
    router.add(
        "monitor.poll_now",
        |app: App, params: PollNowParams| async move { poll::poll_now(&app, params) },
    );
}

#[cfg(test)]
mod tests {
    use super::ping_advice;

    #[test]
    fn whoever_has_only_the_ping_program_left_is_told_what_helps_on_this_system() {
        let (windows, others) = (ping_advice(true), ping_advice(false));
        assert!(windows.contains("security software"), "{windows}");
        assert!(!windows.contains("sysctl"), "{windows}");
        assert!(others.contains("sysctl"), "{others}");
        assert!(!others.contains("Windows"), "{others}");
    }
}
