//! Where changes are kept, how they are summarised, and the lock that keeps
//! two applies off one device.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::util::now_ms;
use nocturne_app::{App, inventory};
use nocturne_drivers::hier::Syntax;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::compare;
use crate::model::{
    Change, ChangeState, ChangeSummary, DeviceSummary, GuardPlan, Origin, RiskLevel, Step, Target,
    TargetState,
};
use crate::protect;

pub const COLLECTION: &str = "changes";

/// The dead-man switches that are armed, one per device. They are kept apart
/// from the changes they were armed for: a change is written down only once a
/// device is done with, and starts over when it is planned again, and the
/// switch fires all the same.
pub const GUARDS: &str = "changes.guards";

pub fn get(app: &App, id: &str) -> AppResult<Change> {
    app.store().require(COLLECTION, id, "change")
}

/// Write the change back, stamp it and tell everyone.
pub fn save(app: &App, change: &mut Change) -> AppResult<ChangeSummary> {
    change.updated_at = now_ms();
    app.store().put(COLLECTION, &change.id, change)?;
    let summary = summary(app, change);
    app.publish("changes.changed", &summary);
    Ok(summary)
}

/// Write the change back without announcing it (for intermediate steps of an
/// apply, which announce their own progress).
pub fn store(app: &App, change: &mut Change) -> AppResult<()> {
    change.updated_at = now_ms();
    app.store().put(COLLECTION, &change.id, change)
}

pub fn delete(app: &App, id: &str) -> AppResult<bool> {
    app.store().delete(COLLECTION, id)
}

/// A dead-man switch armed on a device, which Nocturne has not cancelled
/// since. (Somebody may have, at the device: nothing tells Nocturne.)
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArmedGuard {
    pub change_id: String,
    /// What the change was called, for whoever reads this once it is gone.
    pub title: String,
    pub guard: GuardPlan,
    /// By Nocturne's clock.
    pub armed_at: i64,
    /// The configuration the device had before that change.
    pub before_version_id: Option<i64>,
}

impl ArmedGuard {
    pub fn fires_at(&self) -> i64 {
        self.guard.fires_at(self.armed_at)
    }
}

/// Keep that a device's switch is armed. A device is not left without its
/// switch because this could not be written down, so that is only logged.
pub fn guard_armed(app: &App, device_id: &str, armed: &ArmedGuard) {
    if let Err(err) = app.store().put(GUARDS, device_id, armed) {
        tracing::error!(%err, device_id, "an armed dead-man switch could not be recorded");
    }
}

/// Keep that it was cancelled.
pub fn guard_cancelled(app: &App, device_id: &str) {
    if let Err(err) = app.store().delete(GUARDS, device_id) {
        tracing::error!(%err, device_id, "a cancelled dead-man switch could not be recorded");
    }
}

/// What is kept of a device's switch, whether or not its time has passed.
pub fn guard_on_record(app: &App, device_id: &str) -> Option<ArmedGuard> {
    app.store().get(GUARDS, device_id).unwrap_or_else(|err| {
        tracing::error!(%err, device_id, "what is kept of a dead-man switch cannot be read");
        None
    })
}

/// A switch an earlier change left armed on a device, still to fire.
pub struct LeftArmed {
    pub armed: ArmedGuard,
    /// The device still holds something of that change: the switch is its way
    /// back. When it is as it was before the change (put right by hand, or
    /// rolled back on a device that would not cancel the switch), nothing is
    /// left for the switch to undo.
    pub needed: bool,
}

/// The switch that is still to fire on a device, if one was left armed there,
/// judged by the configuration `now` that the device holds.
pub fn guard_left(
    app: &App,
    device_id: &str,
    now: &str,
    syntax: Syntax,
) -> AppResult<Option<LeftArmed>> {
    let left: Option<ArmedGuard> = app.store().get(GUARDS, device_id)?;
    Ok(left.filter(|left| left.fires_at() > now_ms()).map(|armed| {
        let before = armed
            .before_version_id
            .and_then(|id| app.store().config_get(id).ok());
        LeftArmed {
            needed: before.is_none_or(|(_, before)| {
                !compare::differences_of(&before, now, syntax).is_empty()
            }),
            armed,
        }
    }))
}

/// The names of a change's devices, with a placeholder for ones that have
/// since been deleted from the inventory.
pub fn device_names(app: &App, change: &Change) -> HashMap<String, String> {
    change
        .targets
        .iter()
        .map(|target| {
            let name = inventory::get(app, &target.device_id)
                .map(|device| device.name)
                .unwrap_or_else(|_| format!("deleted device {}", target.device_id));
            (target.device_id.clone(), name)
        })
        .collect()
}

pub fn summary(app: &App, change: &Change) -> ChangeSummary {
    let names = device_names(app, change);
    let devices: Vec<DeviceSummary> = change
        .targets
        .iter()
        .map(|target| DeviceSummary {
            device_id: target.device_id.clone(),
            name: names
                .get(&target.device_id)
                .cloned()
                .unwrap_or_else(|| target.device_id.clone()),
            planned: target.plan.is_some(),
            risk: target.plan.as_ref().map(|plan| plan.risk.level),
            protected_hits: target
                .plan
                .as_ref()
                .map(|plan| protect::touched(&plan.protected_hits))
                .unwrap_or(0),
            commands: target
                .plan
                .as_ref()
                .map(|plan| plan.commands.len())
                .unwrap_or(0),
            state: target.result.as_ref().map(|result| result.state),
        })
        .collect();
    ChangeSummary {
        id: change.id.clone(),
        title: change.title.clone(),
        description: change.description.clone(),
        origin: change.origin,
        state: change.state,
        ticket: change.ticket.clone(),
        created_at: change.created_at,
        updated_at: change.updated_at,
        created_by: change.created_by.clone(),
        job_id: change.job_id.clone(),
        risk: devices.iter().filter_map(|device| device.risk).max(),
        protected_hits: devices.iter().map(|device| device.protected_hits).sum(),
        approved_by: change.approval.as_ref().map(|approval| approval.by.clone()),
        devices,
    }
}

/// Worst risk over the planned targets, if every target is planned.
pub fn overall_risk(change: &Change) -> Option<RiskLevel> {
    change
        .targets
        .iter()
        .map(|target| target.plan.as_ref().map(|plan| plan.risk.level))
        .collect::<Option<Vec<_>>>()
        .and_then(|levels| levels.into_iter().max())
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub state: Option<String>,
    pub device_id: Option<String>,
    pub origin: Option<Origin>,
    pub limit: Option<usize>,
    /// The id of the last change of the previous page.
    pub cursor: Option<String>,
}

/// Newest first, after `cursor`, at most `limit`.
pub fn list(app: &App, filter: &Filter) -> AppResult<Vec<ChangeSummary>> {
    let mut changes: Vec<Change> = app.store().list(COLLECTION)?;
    changes.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    let mut rows: Vec<&Change> = changes
        .iter()
        .filter(|change| match filter.state.as_deref() {
            None | Some("") => true,
            Some("open") => !change.state.is_finished(),
            Some(state) => change.state.as_str() == state,
        })
        .filter(|change| match &filter.device_id {
            None => true,
            Some(id) => change.targets.iter().any(|target| &target.device_id == id),
        })
        .filter(|change| match filter.origin {
            None => true,
            Some(origin) => change.origin == origin,
        })
        .collect();
    if let Some(cursor) = &filter.cursor {
        match rows.iter().position(|change| &change.id == cursor) {
            Some(at) => rows.drain(..=at).for_each(drop),
            None => {
                return Err(AppError::invalid(
                    "the page cursor does not name a change in this list; start from the beginning",
                ));
            }
        }
    }
    rows.truncate(filter.limit.unwrap_or(50).clamp(1, 500));
    Ok(rows
        .into_iter()
        .map(|change| summary(app, change))
        .collect())
}

// -------------------------------------------------------------------- locks

/// Which changes and devices an apply is holding right now. Two applies of
/// one change, or two changes touching one device, must never run at once:
/// the second one is refused with the name of the change that is in the way,
/// rather than queued behind a device session it would wait minutes for.
#[derive(Default)]
pub struct ChangesState {
    busy: Mutex<Busy>,
    /// Held while a change's undo is looked for and created, or the change is
    /// marked by one: two asked for at the same moment would each find none.
    pub(crate) undoing: Mutex<()>,
}

#[derive(Default)]
struct Busy {
    changes: HashSet<String>,
    /// device id → the change applying to it.
    devices: HashMap<String, String>,
}

/// Releases the claim when it is dropped, whatever ended the apply.
pub struct Claim {
    state: Arc<ChangesState>,
    change_id: String,
    devices: Vec<String>,
}

impl Drop for Claim {
    fn drop(&mut self) {
        let mut busy = self.state.busy.lock();
        busy.changes.remove(&self.change_id);
        for device in &self.devices {
            busy.devices.remove(device);
        }
    }
}

/// Take the change and its devices, or say who has them.
pub fn claim(app: &App, change: &Change, what: &str) -> AppResult<Claim> {
    let state = app.state::<ChangesState>();
    let devices: Vec<String> = change
        .targets
        .iter()
        .map(|target| target.device_id.clone())
        .collect();
    let mut busy = state.busy.lock();
    if busy.changes.contains(&change.id) {
        return Err(AppError::conflict(format!(
            "`{}` is already being {what}; wait for it to finish",
            change.title
        )));
    }
    if let Some((device, holder)) = devices
        .iter()
        .find_map(|id| busy.devices.get(id).map(|holder| (id, holder.clone())))
    {
        let name = inventory::get(app, device)
            .map(|device| device.name)
            .unwrap_or_else(|_| device.clone());
        let title = app
            .store()
            .get::<Change>(COLLECTION, &holder)
            .ok()
            .flatten()
            .map(|change| change.title)
            .unwrap_or_else(|| holder.clone());
        return Err(AppError::conflict(format!(
            "another change (`{title}`) is being applied to `{name}` right now; only one change may touch a device at a time"
        )));
    }
    busy.changes.insert(change.id.clone());
    for device in &devices {
        busy.devices.insert(device.clone(), change.id.clone());
    }
    drop(busy);
    Ok(Claim {
        state,
        change_id: change.id.clone(),
        devices,
    })
}

/// What the step says that stands for what nobody lived to write down. It is
/// named `apply`, which is what makes the device one that can be undone.
const NOT_KNOWN: &str = "nothing was written down after this began: how much of the change the device took is not known";

/// Write into a device's result that nobody works on it any more (`how`), and
/// whether the device may hold some of the change. Says whether it does.
pub(crate) fn interrupted(app: &App, change_id: &str, target: &mut Target, how: &str) -> bool {
    let device = inventory::get(app, &target.device_id)
        .map(|device| device.name)
        .unwrap_or_else(|_| target.device_id.clone());
    let result = target.result.get_or_insert_with(Default::default);
    match result.state {
        TargetState::Applying => {}
        // `apply::run` stamps every device before it starts on the first, and
        // each writes itself `applying` before anything is sent to it. Without
        // the stamp the record is from before that was so, and says nothing.
        TargetState::Pending if result.started_at > 0 => {
            result.state = TargetState::Skipped;
            result.finished_at = Some(now_ms());
            result.error = Some(format!(
                "{how}, before anything was sent to `{device}`: this change did not touch it"
            ));
            return false;
        }
        TargetState::Pending => {}
        _ => return false,
    }
    // The apply it died in may have armed the device's switch, and nobody is
    // there to cancel it any more. One from an earlier run of the same change
    // is not that one, unless it has still to fire: the clock may have been
    // set back in between, and a switch that runs is never left unsaid.
    let armed = guard_on_record(app, &target.device_id).filter(|armed| {
        armed.change_id == change_id
            && (armed.armed_at >= result.started_at || armed.fires_at() > now_ms())
    });
    result.steps.push(Step {
        name: "apply".into(),
        ok: false,
        detail: NOT_KNOWN.into(),
        at: now_ms(),
    });
    result.finished_at = Some(now_ms());
    // A device type nothing is worked out for is offered no way back.
    let why_not = target
        .plan
        .as_ref()
        .map(|plan| plan.no_way_back.as_str())
        .filter(|why| !why.is_empty());
    let mut check = format!(
        "{how}, while it was working on `{device}`: check it, its configuration may be half-changed"
    );
    if why_not.is_none() {
        check.push_str(", and nothing says that it was saved");
    }
    let back = match result.before_version_id {
        Some(id) if why_not.is_some() => format!(
            ". Nothing was sent to undo it. What it held before is kept as version {id}: compare that with what it holds now"
        ),
        Some(id) => format!(
            ". What it held before is kept as version {id}: \"Roll back…\" on this change works out the way back from what it holds now"
        ),
        None => String::new(),
    };
    result.state = if armed.is_some() {
        TargetState::GuardFired
    } else if why_not.is_some() {
        TargetState::LeftAsIs
    } else {
        TargetState::Failed
    };
    result.error = Some(match armed {
        None => format!("{check}{back}."),
        Some(armed) => format!(
            "{check}{back}. {}",
            crate::apply::left_behind(&device, &armed)
        ),
    });
    true
}

/// Close a change nobody is applying any more: every device that was not done
/// with says what is known of it. Gives back the devices to look at.
pub(crate) fn abandon(app: &App, change: &mut Change, how: &str) -> AppResult<Vec<String>> {
    let names = device_names(app, change);
    let change_id = change.id.clone();
    let mut to_check = Vec::new();
    for target in &mut change.targets {
        if interrupted(app, &change_id, target, how) {
            to_check.extend(names.get(&target.device_id).cloned());
        }
    }
    change.state = match crate::apply::outcome(change) {
        // Nobody cancelled it, and it may be planned again.
        ChangeState::Cancelled => ChangeState::Failed,
        state => state,
    };
    change.job_id = None;
    save(app, change)?;
    // What an undo had put back by then is put back.
    crate::rollback::undone(app, change);
    app.audit(
        "changes.interrupted",
        None,
        format!(
            "Change `{}` was interrupted. {how}{}",
            change.title,
            if to_check.is_empty() {
                ": no device was being changed at that moment".to_string()
            } else {
                format!(" — check these devices: {}", to_check.join(", "))
            }
        ),
        serde_json::json!({"change_id": change.id, "devices": to_check}),
    );
    Ok(to_check)
}

/// Changes left `applying` by a process that stopped: nobody is driving them
/// any more, so they are closed, naming the devices to check.
///
/// Each by itself: a record that cannot be read, or written, must not keep
/// the others from being told.
pub fn recover_interrupted(app: &App) -> AppResult<usize> {
    let changes: Vec<serde_json::Value> = app.store().list(COLLECTION)?;
    let mut recovered = 0;
    for stored in changes {
        if stored["state"] != ChangeState::Applying.as_str() {
            continue;
        }
        let id = stored["id"].as_str().unwrap_or_default().to_string();
        let closed = serde_json::from_value::<Change>(stored)
            .map_err(AppError::from)
            .and_then(|mut change| {
                abandon(app, &mut change, "Nocturne was closed during the apply")
            });
        match closed {
            Ok(_) => recovered += 1,
            Err(err) => {
                tracing::error!(%err, change_id = id, "an interrupted change could not be closed");
            }
        }
    }
    Ok(recovered)
}
