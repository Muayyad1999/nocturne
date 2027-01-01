//! A step is done whole or not at all, also when the program is ended in the
//! middle of it.
//!
//! The inventory writes device by device, and the record of the step comes
//! after all of them. So what was there before is put down first, and it is
//! taken away in the same moment the step is written. Whatever still lies
//! there when the program starts is a step that was cut off.

use std::collections::HashSet;

use nocturne_app::error::AppResult;
use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::model::Device;
use nocturne_app::util::new_id;
use nocturne_app::{App, credentials};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::{self, World};

/// What it takes to undo a step that has no record yet.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Before {
    /// When it began: nothing older is of its making.
    pub at: i64,
    /// The devices it writes, as they were.
    pub devices: Vec<Device>,
    /// The names of the devices it makes.
    pub makes: Vec<String>,
    /// The names of the entries of the vault it makes. Never what is in them.
    pub logins: Vec<String>,
}

/// A step that was refused or cut off on the way: put everything back, and let
/// go of it whatever comes of that. At the next start others will have written
/// in these devices, and that must not be put back with it.
pub fn give_up(app: &App, step: &str, before: &Before) {
    if let Err(err) = take_back(app, before).and(db::finished(app, step)) {
        tracing::error!(%err, "what a refused step had written could not all be put back");
    }
}

/// Put everything back as it was before.
///
/// One thing that cannot be is no reason to leave the others: they are tried
/// once, and nobody comes back to them.
fn take_back(app: &App, before: &Before) -> AppResult<()> {
    let world = World::load(app)?;
    let names: HashSet<String> = before
        .makes
        .iter()
        .map(|name| name.to_lowercase())
        .collect();
    let made: Vec<String> = world
        .rows
        .iter()
        .map(|row| &row.device)
        .filter(|device| {
            device.created_at >= before.at
                && names.contains(&device.name.to_lowercase())
                && !world.has_record(&device.id)
        })
        .map(|device| device.id.clone())
        .collect();
    if !made.is_empty()
        && let Err(err) = inventory::delete(app, &made)
    {
        tracing::error!(%err, "what half a step had added stays");
    }
    put_devices_back(app, &world, &before.devices);
    for entry in credentials::list(app)? {
        if entry.created_at >= before.at
            && before.logins.contains(&entry.name)
            && let Err(err) = credentials::delete(app, &entry.id)
        {
            tracing::warn!(%err, "a login of a list that was not taken in stays in the vault");
        }
    }
    Ok(())
}

fn put_devices_back(app: &App, world: &World, devices: &[Device]) {
    let changed: Vec<&Device> = devices
        .iter()
        .filter(|was| {
            world
                .device(&was.id)
                .is_some_and(|is| as_it_was(is) != as_it_was(was))
        })
        .collect();
    // Two that had changed names with each other are in each other's way, so
    // every name is free before the first is given back.
    let aside = changed.iter().map(|device| {
        let input = DeviceInput {
            name: Some(format!("{} ({})", device.name, new_id())),
            ..DeviceInput::default()
        };
        (device, input)
    });
    let back = changed.iter().map(|device| (device, as_it_was(device)));
    for (device, input) in aside.chain(back) {
        if let Err(err) = inventory::update(app, &device.id, input) {
            tracing::error!(device = %device.id, %err, "a device could not be put back");
        }
    }
}

/// Everything of a device that can be written here.
fn as_it_was(device: &Device) -> DeviceInput {
    DeviceInput {
        name: Some(device.name.clone()),
        address: Some(device.address.clone()),
        port: Some(device.port.unwrap_or_default()),
        notes: Some(device.notes.clone()),
        tags: Some(device.tags.clone()),
        role: Some(device.role.clone()),
        monitor: Some(device.monitor.clone()),
        ..DeviceInput::default()
    }
}

/// Finish what was cut off: a step without its record is put back, and one
/// that was being taken back is taken back to the end.
pub fn recover(app: &App) -> AppResult<()> {
    for (step, before) in db::unfinished(app)? {
        match before {
            Some(before) => {
                give_up(app, &step, &before);
                app.audit(
                    "cameras.save",
                    None,
                    "Nocturne was ended in the middle of a step: what it had written was put back",
                    json!({"step": step, "devices": before.devices.len()}),
                );
            }
            // What somebody has worked on since stays, so this can be tried at
            // every start until it is done.
            None => match super::finish_undo(app, &step) {
                Ok(gone) => {
                    db::finished(app, &step)?;
                    app.audit(
                        "cameras.undo",
                        None,
                        "Nocturne was ended while a step was being taken back: that is done now",
                        json!({
                            "step": step,
                            "removed": gone.removed,
                            "kept": gone.kept,
                            "logins_kept": gone.logins_kept,
                        }),
                    );
                }
                Err(err) => {
                    tracing::error!(%err, "a step is still not taken back; the next start tries again");
                }
            },
        }
    }
    Ok(())
}
