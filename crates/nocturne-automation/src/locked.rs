//! Unattended work and a locked vault.
//!
//! After a start with a master password nothing that logs in to a device can
//! work until somebody has typed it. A schedule that came due in those hours
//! would fail at every device it is for and count as run, and its next slot
//! may be a day away; so would the burst of a trigger. Both wait instead, and
//! start with the first look after the vault was opened, for as long as a
//! schedule is caught up on (`catch_up_within_s`).
//!
//! What a person starts by hand does not wait: they are there to read why it
//! did not work, and to unlock.

use nocturne_app::model::Device;
use nocturne_app::{App, connect, credentials};
use serde_json::Value;

use crate::model::{ActionCall, Filter, Selector};
use crate::{db, select};

/// Has this call to wait for the master password? Only when something it is
/// for is behind the lock: a schedule that asks nothing but a lab goes on.
///
/// `burst` is what a trigger hands the call as `device_ids`; empty for a
/// schedule.
pub(crate) fn holds_back(app: &App, action: &ActionCall, burst: &[String]) -> bool {
    if !app.vault().is_locked() {
        return false;
    }
    match action.method.trim() {
        // It reads over SNMP with the credentials it names and logs in nowhere.
        "discovery.scan" => action.params["snmp_credential_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|id| credentials::behind_the_lock(app, id)),
        _ => logs_in_to(app, action, burst)
            .iter()
            .any(|device| connect::waits_for_the_vault(app, device)),
    }
}

/// The devices this call would log in to, as far as that can be told before
/// it runs. A call this cannot work out (a task that is gone, a device that
/// was deleted) is not held back: it runs, and says itself what is wrong.
fn logs_in_to(app: &App, action: &ActionCall, burst: &[String]) -> Vec<Device> {
    let named = |value: &Value| serde_json::from_value::<Selector>(value.clone()).ok();
    let mut selection = match action.method.trim() {
        "tasks.run" => {
            let task = action.params["id"]
                .as_str()
                .and_then(|id| db::task(app, id).ok());
            let narrowed = named(&action.params).filter(|select| !select.device_ids.is_empty());
            match (narrowed, task) {
                (Some(narrowed), Some(_)) => narrowed,
                (None, Some(task)) => task.select,
                (_, None) => return Vec::new(),
            }
        }
        // Without a word about where, a backup is of everything.
        "config.backup" => named(&action.params)
            .filter(|select| !select.is_empty())
            .unwrap_or_else(|| Selector {
                filter: Some(Filter::default()),
                ..Selector::default()
            }),
        "collect.run" => {
            let mut select = named(&action.params).unwrap_or_default();
            select
                .device_ids
                .extend(action.params["id"].as_str().map(str::to_string));
            select
        }
        "runner.run" | "playbooks.run" => named(&action.params).unwrap_or_default(),
        // The rest of the allow-list works on what is stored.
        _ => return Vec::new(),
    };
    if !burst.is_empty() {
        selection.device_ids = burst.to_vec();
        if action.method.trim() == "tasks.run" {
            selection.filter = None;
        }
    }
    select::resolve(app, &selection).unwrap_or_default()
}
