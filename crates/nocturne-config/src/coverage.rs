//! What is backed up and what is not saved: the coverage table and the
//! devices whose running configuration differs from their startup configuration.

use std::collections::{BTreeMap, HashMap};

use nocturne_app::inventory::DeviceFilter;
use nocturne_app::{App, AppResult, Router};
use serde::{Deserialize, Serialize};

use crate::backup::{self, BackupStatus};
use crate::redact::Redaction;
use crate::scope::{self, Target};
use crate::versions::{self, ConfigVersion, Kind};
use crate::{blocking, db, diff};

/// The latest stored version of one kind, as the coverage table shows it.
#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub version_id: i64,
    /// What a person calls it: its number in the history of this kind.
    pub number: u32,
    /// How many versions of this kind are stored. Running and startup are two
    /// histories; only together do they make up [`Coverage::versions`].
    pub versions: u64,
    /// When a fetch last returned this content.
    pub fetched_at: i64,
    pub lines: u32,
    pub sha256: String,
}

impl Snapshot {
    fn of(version: ConfigVersion, versions: u64) -> Self {
        Snapshot {
            version_id: version.id,
            number: version.number,
            versions,
            fetched_at: version.last_seen,
            lines: version.lines,
            sha256: version.sha256,
        }
    }
}

/// What is known about a history of which no version is stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Absent {
    /// It had versions, and all of them have been deleted. That is not the
    /// same as never having been captured.
    pub deleted: bool,
    /// The number the last of them had.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_number: Option<u32>,
    /// Why the last backup that worked did not bring one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// One row of the backup coverage table.
#[derive(Debug, Serialize)]
pub struct Coverage {
    pub device_id: String,
    pub name: String,
    /// The device type in use; empty when it is not known yet.
    pub profile: String,
    pub lab: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<Snapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub startup: Option<Snapshot>,
    /// Stored versions of both kinds.
    pub versions: u64,
    /// It has one configuration and keeps what is entered by itself: there is
    /// no startup configuration, and nothing of it can be unsaved.
    pub saves_itself: bool,
    /// For each kind of which nothing is stored: what is known about why. A
    /// kind that is neither stored nor in here has never been looked for.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub absent: BTreeMap<Kind, Absent>,
    /// When the running configuration was last seen to differ from the version before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_change_at: Option<i64>,
    /// Why the most recent backup attempt failed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_attempt_at: Option<i64>,
    /// Why this device is not backed up at all (monitor-only, no configuration command).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skipped: Option<String>,
}

fn statuses(app: &App) -> AppResult<HashMap<String, BackupStatus>> {
    Ok(app
        .store()
        .list::<BackupStatus>(backup::STATUS)?
        .into_iter()
        .map(|status| (status.device_id.clone(), status))
        .collect())
}

pub(crate) fn devices(app: &App, targets: Vec<Target>) -> AppResult<Vec<Coverage>> {
    let ids: Vec<&str> = targets
        .iter()
        .map(|target| target.device.id.as_str())
        .collect();
    let mut running = versions::latest_of_each(app, &ids, Kind::Running)?;
    let mut startup = versions::latest_of_each(app, &ids, Kind::Startup)?;
    let mut statuses = statuses(app)?;
    // (running versions, startup versions) per device.
    let mut counts: HashMap<String, (u64, u64)> = HashMap::new();
    for (device_id, kind, count) in db::counts(app.store())? {
        let entry = counts.entry(device_id).or_default();
        if kind == Kind::Running.as_str() {
            entry.0 += count;
        } else {
            entry.1 += count;
        }
    }
    let mut last_numbers: HashMap<(String, String), u32> = db::counters(app.store())?
        .into_iter()
        .map(|(device_id, kind, last)| ((device_id, kind), last))
        .collect();
    let mut absent = |status: &BackupStatus, device_id: &str, kind: Kind| {
        let last_number = last_numbers.remove(&(device_id.to_string(), kind.as_str().to_string()));
        let (captured, note) = match kind {
            Kind::Running => (status.captured.running, &status.captured.running_note),
            Kind::Startup => (status.captured.startup, &status.captured.startup_note),
        };
        let absent = Absent {
            // What a backup stored before versions had numbers has left no number behind.
            deleted: last_number.is_some() || captured.is_some(),
            last_number,
            note: note.clone(),
        };
        (absent.deleted || absent.note.is_some()).then_some((kind, absent))
    };

    Ok(targets
        .into_iter()
        .map(|target| {
            let id = &target.device.id;
            let (running_versions, startup_versions) = counts.get(id).copied().unwrap_or_default();
            let running = running.remove(id);
            let status = statuses.remove(id).unwrap_or_default();
            let absent = [
                (Kind::Running, running_versions),
                (Kind::Startup, startup_versions),
            ]
            .into_iter()
            .filter(|(_, versions)| *versions == 0)
            .filter_map(|(kind, _)| absent(&status, id, kind))
            .collect();
            Coverage {
                // A first backup is not a change: there has to be a version it differs from.
                last_change_at: running
                    .as_ref()
                    .filter(|_| running_versions > 1)
                    .map(|version| version.first_seen),
                running: running.map(|version| Snapshot::of(version, running_versions)),
                startup: startup
                    .remove(id)
                    .map(|version| Snapshot::of(version, startup_versions)),
                versions: running_versions + startup_versions,
                saves_itself: target.saves_itself(app),
                absent,
                last_error: status.last_error,
                last_attempt_at: status.last_attempt_at,
                skipped: status.skipped,
                lab: target.device.lab.is_some(),
                profile: target.profile,
                name: target.device.name,
                device_id: target.device.id,
            }
        })
        .collect())
}

/// A device whose running configuration differs from its startup configuration.
#[derive(Debug, Serialize)]
pub struct Unsaved {
    pub device_id: String,
    pub name: String,
    pub lab: bool,
    pub running_version_id: i64,
    pub startup_version_id: i64,
    /// Lines in the running configuration that the startup configuration lacks.
    pub added: usize,
    /// Lines in the startup configuration that the running configuration lacks.
    pub removed: usize,
    /// When the two were read (in one session).
    pub fetched_at: i64,
}

/// A device for which the question cannot be answered, and why.
#[derive(Debug, Serialize)]
pub struct NotComparable {
    pub device_id: String,
    pub name: String,
    pub lab: bool,
    pub reason: String,
}

#[derive(Debug, Default, Serialize)]
pub struct UnsavedReport {
    pub devices: Vec<Unsaved>,
    /// Devices whose running and startup configurations agree.
    pub saved: usize,
    /// Devices that keep what is entered by themselves. The question does not
    /// arise for them, so they are neither saved nor unknown.
    pub saves_itself: usize,
    pub not_comparable: Vec<NotComparable>,
}

/// Whether a device's running configuration is saved, as far as its last backup can tell.
enum Saved {
    Yes,
    No(Unsaved),
    /// The device has one configuration, which is always saved.
    ByItself,
    /// There is no pair of configurations to compare; says why.
    Unknown(String),
}

/// The two configurations a device's last backup read, in one session.
pub(crate) struct Pair {
    pub running: (ConfigVersion, String),
    pub startup: (ConfigVersion, String),
    pub fetched_at: i64,
}

/// The pair of configurations the question "is it saved?" is about, or why
/// there is none.
pub(crate) fn last_pair(app: &App, target: &Target) -> AppResult<Result<Pair, String>> {
    pair(app, &backup::status_of(app, &target.device.id)?)
}

fn pair(app: &App, status: &BackupStatus) -> AppResult<Result<Pair, String>> {
    let Some(fetched_at) = status.last_success_at else {
        return Ok(Err(match (&status.skipped, &status.last_error) {
            (Some(reason), _) => format!("not backed up: {reason}"),
            (None, Some(error)) => format!("no backup yet; the last attempt failed: {error}"),
            (None, None) => "no backup yet".to_string(),
        }));
    };
    let captured = &status.captured;
    let absent = |kind: Kind, note: &Option<String>| {
        note.clone()
            .unwrap_or_else(|| format!("the {} was not part of the last backup", kind.label()))
    };
    let (running_id, startup_id) = match (captured.running, captured.startup) {
        (Some(running), Some(startup)) => (running, startup),
        (None, _) => return Ok(Err(absent(Kind::Running, &captured.running_note))),
        (_, None) => return Ok(Err(absent(Kind::Startup, &captured.startup_note))),
    };
    let (Ok(running), Ok(startup)) = (
        versions::read(app, running_id),
        versions::read(app, startup_id),
    ) else {
        return Ok(Err(
            "the versions of the last backup are no longer stored; back the device up again".into(),
        ));
    };
    Ok(Ok(Pair {
        running,
        startup,
        fetched_at,
    }))
}

fn saved(
    app: &App,
    target: &Target,
    status: &BackupStatus,
    redactions: &mut HashMap<String, Redaction>,
) -> AppResult<Saved> {
    if target.saves_itself(app) {
        return Ok(Saved::ByItself);
    }
    let pair = match pair(app, status)? {
        Ok(pair) => pair,
        Err(reason) => return Ok(Saved::Unknown(reason)),
    };
    let ((running, running_text), (startup, startup_text)) = (pair.running, pair.startup);
    if running.sha256 == startup.sha256 {
        return Ok(Saved::Yes);
    }
    let lines = diff::unsaved(app, target, &startup_text, &running_text);
    if lines.added == 0 && lines.removed == 0 {
        return Ok(Saved::Yes);
    }
    // The lines are shown with their secrets hidden, and are counted that way.
    let redaction = redactions
        .entry(target.profile.clone())
        .or_insert_with(|| Redaction::for_profiles(app, [target.profile.as_str()]));
    let lines = diff::unsaved(
        app,
        target,
        &redaction.text(&startup_text),
        &redaction.text(&running_text),
    );
    Ok(Saved::No(Unsaved {
        device_id: target.device.id.clone(),
        name: target.device.name.clone(),
        lab: target.device.lab.is_some(),
        running_version_id: running.id,
        startup_version_id: startup.id,
        added: lines.added,
        removed: lines.removed,
        fetched_at: pair.fetched_at,
    }))
}

pub(crate) fn unsaved(app: &App, targets: Vec<Target>) -> AppResult<UnsavedReport> {
    let mut statuses = statuses(app)?;
    let mut report = UnsavedReport::default();
    let mut redactions = HashMap::new();
    for target in targets {
        let status = statuses.remove(&target.device.id).unwrap_or_default();
        match saved(app, &target, &status, &mut redactions)? {
            Saved::No(unsaved) => report.devices.push(unsaved),
            Saved::Yes => report.saved += 1,
            Saved::ByItself => report.saves_itself += 1,
            Saved::Unknown(reason) => report.not_comparable.push(NotComparable {
                lab: target.device.lab.is_some(),
                name: target.device.name,
                device_id: target.device.id,
                reason,
            }),
        }
    }
    Ok(report)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ScopeParams {
    device_ids: Option<Vec<String>>,
    filter: Option<DeviceFilter>,
}

pub(crate) fn register(router: &mut Router) {
    router.add(
        "config.devices",
        |app: App, params: ScopeParams| async move {
            let targets =
                scope::targets(&app, params.device_ids.as_deref(), params.filter.as_ref())?;
            blocking(move || devices(&app, targets)).await
        },
    );
    router.add(
        "config.unsaved",
        |app: App, params: ScopeParams| async move {
            let targets =
                scope::targets(&app, params.device_ids.as_deref(), params.filter.as_ref())?;
            blocking(move || unsaved(&app, targets)).await
        },
    );
}
