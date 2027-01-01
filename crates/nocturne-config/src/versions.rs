//! Stored configuration versions: reading, pinning, deleting and retention.
//!
//! A device has two histories, one per [`Kind`], and a version is always shown
//! as part of one of them: with its number in it, from when until when it was
//! the newest, the lines it added and removed against the version before it,
//! and the change of ours it belongs to.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult, Router, inventory};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::redact::Redaction;
use crate::scope;
use crate::settings::ConfigSettings;
use crate::{blocking, db, diff};

/// Which of a device's configurations a version is.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Running,
    Startup,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Running => "running",
            Kind::Startup => "startup",
        }
    }

    /// The name engineers use for it.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Running => "running-config",
            Kind::Startup => "startup-config",
        }
    }
}

/// [`Kind::label`] of a stored row, whose kind is text.
fn label_of(kind: &str) -> &str {
    if kind == Kind::Startup.as_str() {
        Kind::Startup.label()
    } else {
        Kind::Running.label()
    }
}

/// What a change of ours has to do with a stored version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeRole {
    /// The configuration the change was sent to, and what its way back needs.
    Before,
    /// What the change left on the device.
    After,
    /// The copy of that which the change itself saved.
    Saved,
}

/// A change of ours a version belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionChange {
    pub id: String,
    pub role: ChangeRole,
    /// What the change is called. Absent when nobody could be asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Its state today: `applied`, `rolled_back`, …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    /// The record of the change has been deleted since.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

// How the change pipeline says which change a version belongs to: in the note
// of the versions it stores, and in the reason for which it pins one.
const BEFORE_CHANGE: &str = "before change ";
const AFTER_CHANGE: &str = "after change ";
const PINNED_FOR_CHANGE: &str = "needed to roll back change ";

/// One stored version of a device's configuration (without its text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigVersion {
    /// What methods and links go by. Counted over all devices together.
    pub id: i64,
    /// What a person calls it, "version 3": counted from 1 in the history of
    /// this device and kind. Never given to another version, not even when
    /// this one is deleted.
    #[serde(default)]
    pub number: u32,
    pub device_id: String,
    /// `running` or `startup`.
    pub kind: String,
    pub sha256: String,
    pub lines: u32,
    /// How large the text is. Absent when it cannot be read any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// When this content was first fetched.
    pub first_seen: i64,
    /// When a fetch last returned exactly this content.
    pub last_seen: i64,
    /// When another version of this kind took its place. Absent while it is the newest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_at: Option<i64>,
    /// What stored it: `manual`, `scheduled`, `assistant`, `event`, `pre-change`, `post-change`, …
    pub origin: String,
    /// Pinned versions are never pruned or deleted.
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pin_reasons: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The version before it that is still stored; absent for the oldest one kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_number: Option<u32>,
    /// Lines it added and removed against `previous_id`, counted as the
    /// comparison of the two shows them. Only `config.versions` says so; with
    /// `previous_id` and without these they have not been counted (yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub added: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<u32>,
    /// The changes of ours it belongs to; named by `config.versions` only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changes: Vec<VersionChange>,
}

impl ConfigVersion {
    /// "version 3 of the running-config", for a sentence.
    pub fn called(&self) -> String {
        format!("version {} of the {}", self.number, label_of(&self.kind))
    }
}

/// The changes of ours that a stored row says it belongs to, not yet named.
fn changes_of(row: &db::VersionRow) -> Vec<VersionChange> {
    let mut changes: Vec<VersionChange> = Vec::new();
    let mut add = |id: &str, role: ChangeRole| {
        let id = id.trim();
        if !id.is_empty() && !changes.iter().any(|known| known.id == id) {
            changes.push(VersionChange {
                id: id.to_string(),
                role,
                title: None,
                state: None,
                gone: false,
            });
        }
    };
    if let Some((id, by_change)) = &row.save {
        add(
            id,
            match by_change {
                Some(true) => ChangeRole::Saved,
                // Not known to have been saved by it, only to hold what it left.
                _ => ChangeRole::After,
            },
        );
    }
    if let Some(id) = row.note.strip_prefix(AFTER_CHANGE) {
        // A saved configuration the change engine stored is the one it saved.
        add(
            id,
            if row.kind == Kind::Startup.as_str() {
                ChangeRole::Saved
            } else {
                ChangeRole::After
            },
        );
    }
    if let Some(id) = row.note.strip_prefix(BEFORE_CHANGE) {
        add(id, ChangeRole::Before);
    }
    for reason in &row.pins {
        if let Some(id) = reason.strip_prefix(PINNED_FOR_CHANGE) {
            add(id, ChangeRole::Before);
        }
    }
    changes
}

/// A row as a version, without its place in the history (see [`placed`]).
fn from_row(app: &App, mut row: db::VersionRow) -> AppResult<ConfigVersion> {
    // The change pipeline stores versions without this feature knowing: one it
    // has not seen before gets its number now, and so do all before it.
    if row.number.is_none() {
        db::number(app.store(), &row.device_id)?;
        row = db::version(app.store(), row.id)?.ok_or_else(|| not_found(row.id))?;
    }
    // A version the change pipeline stored has no metadata yet: measure it once.
    let bytes = match row.bytes {
        Some(bytes) => Some(bytes),
        None => match app.store().config_get(row.id) {
            Ok((_, text)) => {
                let bytes = text.len() as u64;
                db::measured(app.store(), row.id, row.taken_at, bytes)?;
                Some(bytes)
            }
            Err(err) if err.code == "not_found" => return Err(err),
            // One damaged text must not take along the history it stands in,
            // nor the list of all the devices.
            Err(err) => {
                tracing::warn!(%err, version = row.id, "the size of a stored version is not known");
                None
            }
        },
    };
    Ok(ConfigVersion {
        changes: changes_of(&row),
        id: row.id,
        number: row.number.unwrap_or_default(),
        device_id: row.device_id,
        kind: row.kind,
        sha256: row.sha256,
        lines: row.lines,
        bytes,
        first_seen: row.taken_at,
        last_seen: row.last_seen.unwrap_or(row.taken_at).max(row.taken_at),
        replaced_at: None,
        origin: row.source,
        pinned: !row.pins.is_empty(),
        pin_reasons: row.pins,
        note: row.note,
        previous_id: None,
        previous_number: None,
        added: None,
        removed: None,
    })
}

/// A row as a version that knows its neighbours in the history.
fn placed(app: &App, row: db::VersionRow) -> AppResult<ConfigVersion> {
    let neighbours = db::neighbours(app.store(), &row)?;
    let mut version = from_row(app, row)?;
    // Not before it came, whatever the clock was set to in between.
    version.replaced_at = neighbours.replaced_at.map(|at| at.max(version.first_seen));
    if let Some(id) = neighbours.previous
        && let Some(previous) = db::version(app.store(), id)?
    {
        version.previous_id = Some(id);
        // Whatever comes before a numbered version has been numbered with it.
        version.previous_number = previous.number;
    }
    Ok(version)
}

fn not_found(id: i64) -> AppError {
    AppError::not_found(format!("configuration version {id}"))
}

pub fn get(app: &App, id: i64) -> AppResult<ConfigVersion> {
    let row = db::version(app.store(), id)?.ok_or_else(|| not_found(id))?;
    placed(app, row)
}

/// A version and its text, exactly as stored.
pub fn read(app: &App, id: i64) -> AppResult<(ConfigVersion, String)> {
    let version = get(app, id)?;
    let (_, text) = app.store().config_get(id)?;
    Ok((version, text))
}

/// The newest `count` versions of a device, newest first.
pub fn newest(
    app: &App,
    device_id: &str,
    kind: Kind,
    count: usize,
) -> AppResult<Vec<ConfigVersion>> {
    db::newest(app.store(), device_id, kind.as_str(), count)?
        .into_iter()
        .map(|row| from_row(app, row))
        .collect()
}

pub fn latest(app: &App, device_id: &str, kind: Kind) -> AppResult<Option<ConfigVersion>> {
    Ok(newest(app, device_id, kind, 1)?.pop())
}

/// The latest version of a device, or the `not_found` error that says there is no backup yet.
pub fn require_latest(
    app: &App,
    device_name: &str,
    device_id: &str,
    kind: Kind,
) -> AppResult<ConfigVersion> {
    latest(app, device_id, kind)?.ok_or_else(|| no_backup(device_name, kind))
}

pub(crate) fn no_backup(device_name: &str, kind: Kind) -> AppError {
    AppError::new(
        "not_found",
        format!(
            "`{device_name}` has no {} backup yet; back the device up first",
            kind.label()
        ),
    )
}

/// The latest version of each of `device_ids` that has one, keyed by device id.
pub(crate) fn latest_of_each(
    app: &App,
    device_ids: &[&str],
    kind: Kind,
) -> AppResult<BTreeMap<String, ConfigVersion>> {
    db::latest_of_each(app.store(), device_ids, kind.as_str())?
        .into_iter()
        .map(|row| from_row(app, row).map(|version| (version.device_id.clone(), version)))
        .collect()
}

// ------------------------------------------------------------------- history

/// Lines added and removed, version by version, as the comparison of the two
/// shows them: with the secrets hidden. Holds on to the text it made last: a
/// history is counted newest first, so that text is the newer side of the
/// next comparison.
struct Counter<'a> {
    app: &'a App,
    held: Option<(i64, String)>,
    /// What hides the secrets of a device, by device id.
    redactions: HashMap<String, Redaction>,
}

impl<'a> Counter<'a> {
    fn new(app: &'a App) -> Counter<'a> {
        Counter {
            app,
            held: None,
            redactions: HashMap::new(),
        }
    }

    fn count(&mut self, version: &ConfigVersion, against: i64) -> AppResult<(u32, u32)> {
        let app = self.app;
        let redaction = self
            .redactions
            .entry(version.device_id.clone())
            .or_insert_with(|| {
                let profile = scope::target(app, &version.device_id)
                    .map_or_else(|_| String::new(), |target| target.profile);
                Redaction::for_profiles(app, [profile.as_str()])
            });
        let shown =
            |id: i64| -> AppResult<String> { Ok(redaction.text(&app.store().config_get(id)?.1)) };
        let new = match self.held.take() {
            Some((id, text)) if id == version.id => text,
            _ => shown(version.id)?,
        };
        let old = shown(against)?;
        let (added, removed) = diff::count(&old, &new);
        let counted = (added as u32, removed as u32);
        db::record_delta(app.store(), version.id, against, counted.0, counted.1)?;
        self.held = Some((against, old));
        Ok(counted)
    }

    /// The lines, or nothing: a text that has just been deleted or that
    /// cannot be read must not take the list of all the others along.
    fn tried(&mut self, version: &ConfigVersion, against: i64) -> Option<(u32, u32)> {
        match self.count(version, against) {
            Ok(counted) => Some(counted),
            Err(err) => {
                if err.code != "not_found" {
                    tracing::warn!(%err, version = version.id, against, "the lines a version changed could not be counted");
                }
                None
            }
        }
    }
}

/// How many versions are counted before a history is answered with. Day by day
/// there is one new one, or a few. A history from before versions were counted
/// has hundreds: the list does not wait for them, and the rest is counted
/// after it (see [`count_later`]).
const COUNTED_AT_ONCE: usize = 20;

/// Rows of a history as versions that say what they changed, and the ids of
/// those that could not say it yet.
fn with_deltas(app: &App, rows: Vec<db::VersionRow>) -> AppResult<(Vec<ConfigVersion>, Vec<i64>)> {
    let mut counter = Counter::new(app);
    let mut versions = Vec::with_capacity(rows.len());
    let mut counts = 0;
    let mut later = Vec::new();
    for row in rows {
        let counted = row.delta;
        let mut version = match placed(app, row) {
            Ok(version) => version,
            // Removed by retention while the list was being made.
            Err(err) if err.code == "not_found" => continue,
            Err(err) => return Err(err),
        };
        if let Some(previous) = version.previous_id {
            let delta = match counted {
                Some((against, added, removed)) if against == previous => Some((added, removed)),
                // Never counted, or against a version that has been deleted since.
                _ if counts < COUNTED_AT_ONCE => {
                    counts += 1;
                    counter.tried(&version, previous)
                }
                _ => {
                    later.push(version.id);
                    None
                }
            };
            version.added = delta.map(|(added, _)| added);
            version.removed = delta.map(|(_, removed)| removed);
        }
        versions.push(version);
    }
    Ok((versions, later))
}

/// The versions that are being counted just now.
#[derive(Default)]
pub(crate) struct Counting(Mutex<HashSet<i64>>);

/// Count the lines of `ids` after the answer has gone out, and say so with
/// `config.counted` once it is done. Each count is written down by itself, so
/// that a backup that wants to store something does not wait for all of them.
fn count_later(app: &App, mut ids: Vec<i64>) {
    let counting = app.state::<Counting>();
    // A list that is read again meanwhile does not have them counted twice.
    ids.retain(|id| counting.0.lock().insert(*id));
    if ids.is_empty() {
        return;
    }
    let worker = app.clone();
    app.spawn("config.count", async move {
        let app = worker.clone();
        let counted = {
            let ids = ids.clone();
            blocking(move || {
                let mut counter = Counter::new(&worker);
                let mut device_ids = BTreeSet::new();
                for id in ids {
                    // What is left is counted when somebody looks at the list again.
                    if worker.shutdown_token().is_cancelled() {
                        break;
                    }
                    let version = match get(&worker, id) {
                        Ok(version) => version,
                        // Deleted while it was waiting: nobody asks about it any more.
                        Err(err) if err.code == "not_found" => continue,
                        Err(err) => return Err(err),
                    };
                    let counted = version
                        .previous_id
                        .and_then(|previous| counter.tried(&version, previous));
                    if counted.is_some() {
                        device_ids.insert(version.device_id);
                    }
                }
                Ok(device_ids)
            })
            .await
        };
        {
            let counting = app.state::<Counting>();
            let mut counting = counting.0.lock();
            for id in &ids {
                counting.remove(id);
            }
        }
        match counted {
            // Nothing came of it: a list read again because of it would only ask once more.
            Ok(device_ids) if device_ids.is_empty() => {}
            Ok(device_ids) => {
                app.publish("config.counted", &json!({"device_ids": device_ids}));
            }
            Err(err) => {
                tracing::error!(%err, "the lines stored versions changed could not be counted");
            }
        }
    });
}

/// What the change engine answers about one change.
enum Asked {
    Known {
        title: String,
        state: String,
        /// The devices on which it wrote the startup configuration itself.
        saved_on: HashSet<String>,
    },
    /// Its record has been deleted.
    Gone,
    /// The change engine is not in this build, or cannot answer just now.
    Unknown,
}

async fn ask(app: &App, change_id: &str) -> Asked {
    match app.rpc("changes.get", json!({"id": change_id})).await {
        Ok(change) => {
            let text = |value: &serde_json::Value| value.as_str().unwrap_or_default().to_string();
            let targets = change["targets"].as_array().map(Vec::as_slice);
            let saved = |target: &&serde_json::Value| {
                target["result"]["steps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|step| step["name"] == "save" && step["ok"] == true)
            };
            Asked::Known {
                title: text(&change["title"]),
                state: text(&change["state"]),
                saved_on: targets
                    .unwrap_or_default()
                    .iter()
                    .filter(saved)
                    .map(|target| text(&target["device_id"]))
                    .collect(),
            }
        }
        Err(err) if err.code == "not_found" => Asked::Gone,
        Err(_) => Asked::Unknown,
    }
}

/// Name the changes these versions belong to, and find out whether a saved
/// configuration was saved by the change whose result it holds. The change
/// engine is another feature: without it the versions keep the ids.
async fn name_changes(app: &App, versions: &mut [ConfigVersion]) -> AppResult<()> {
    let mut answers: HashMap<String, Asked> = HashMap::new();
    for version in versions {
        for index in 0..version.changes.len() {
            let id = version.changes[index].id.clone();
            if !answers.contains_key(&id) {
                answers.insert(id.clone(), ask(app, &id).await);
            }
            let change = &mut version.changes[index];
            let by_change = match answers.get(&id) {
                Some(Asked::Known {
                    title,
                    state,
                    saved_on,
                }) => {
                    change.title = Some(title.clone()).filter(|title| !title.is_empty());
                    change.state = Some(state.clone()).filter(|state| !state.is_empty());
                    saved_on.contains(&version.device_id)
                }
                Some(Asked::Gone) => {
                    change.gone = true;
                    false
                }
                Some(Asked::Unknown) | None => continue,
            };
            // Only a saved configuration this feature recognised itself is in
            // doubt; one the change engine stored says so in its note.
            let recognised = version.kind == Kind::Startup.as_str()
                && change.role == ChangeRole::After
                && !version.note.starts_with(AFTER_CHANGE);
            if recognised && by_change {
                change.role = ChangeRole::Saved;
                // The answer stays true after the record of the change is deleted.
                db::record_save(app.store(), version.id, &id, Some(true))?;
            }
        }
    }
    Ok(())
}

// ------------------------------------------------------------------- storing

/// What storing a freshly fetched configuration did.
#[derive(Clone, Debug)]
pub struct Stored {
    pub version: ConfigVersion,
    /// The version this one replaced as the latest; `None` when nothing new
    /// was stored or when this is the first version.
    pub previous: Option<ConfigVersion>,
    /// Whether the content is news: it differed from the latest version (or
    /// there was none), and it is not the copy a change of ours has saved.
    pub new: bool,
    /// It is that copy: stored, and news to nobody.
    pub saved_copy: bool,
}

/// How many versions of the running configuration are looked at for the one a
/// newly read startup configuration holds.
const SAVED_LOOKBACK: usize = 10;

/// The change of ours whose result a newly read startup configuration holds,
/// if there is one.
///
/// A change saves the configuration after it has been verified, and nobody
/// reads the saved copy until the next backup. That copy is new to this
/// feature and news to nobody: its lines were planned, approved and recorded
/// with the change, and announcing them again an hour later as "configuration
/// changed" sends somebody to look for a change that nobody made.
fn saved_from(
    app: &App,
    device_id: &str,
    text: &str,
    before: &ConfigVersion,
) -> AppResult<Option<String>> {
    let Ok(target) = scope::target(app, device_id) else {
        return Ok(None);
    };
    let running = db::newest(
        app.store(),
        device_id,
        Kind::Running.as_str(),
        SAVED_LOOKBACK,
    )?;
    let saved = target.comparable(app, text);
    let mut since = true;
    for (index, row) in running.iter().enumerate() {
        // What the device runs now, or what it ran since its startup
        // configuration was last read. Anything older coming back is somebody
        // undoing what was saved since, and that is news. What came before an
        // older one is older too, whatever date a wrong clock gave it.
        since &= row.taken_at >= before.last_seen;
        if index > 0 && !since {
            break;
        }
        let Some(change_id) = row.note.strip_prefix(AFTER_CHANGE) else {
            continue;
        };
        // One that cannot be read proves nothing. The startup configuration is
        // stored by now, and is announced as news rather than lost with an error.
        let left = match app.store().config_get(row.id) {
            Ok((_, left)) => left,
            Err(err) => {
                tracing::warn!(%err, version = row.id, "what a change left cannot be compared with what was saved");
                continue;
            }
        };
        if target.comparable(app, &left) == saved {
            return Ok(Some(change_id.to_string()));
        }
    }
    Ok(None)
}

/// Put a fetched configuration into the core's table, unless it is what the
/// newest version there holds, and say which version has it and whether that is
/// a new one.
///
/// The store asks the same question but goes by the dates: the version taken
/// while the clock was ahead stays its latest, and the text after it would be
/// stored again, and announced, at every backup.
fn put(
    app: &App,
    device_id: &str,
    kind: Kind,
    text: &str,
    origin: &str,
    newest: Option<&ConfigVersion>,
) -> AppResult<(i64, bool)> {
    let store = app.store();
    let by_date = store
        .config_latest(device_id, kind.as_str())?
        .map(|version| version.id);
    // Only an older one: a newer one has just been stored by another backup.
    let misdated = newest.filter(|newest| by_date.is_some_and(|id| id < newest.id));
    if let Some(newest) = misdated
        && store
            .config_get(newest.id)
            .is_ok_and(|(_, held)| held == text)
    {
        return Ok((newest.id, false));
    }
    let (stored, new) = store.config_insert(device_id, kind.as_str(), text, origin, "")?;
    // Back to what the misdated version holds: that is a version of its own.
    if !new
        && misdated.is_some()
        && let Some(id) = db::again(store, stored.id, now_ms(), origin)?
    {
        return Ok((id, true));
    }
    Ok((stored.id, new))
}

/// Store a fetched configuration. Identical content is not stored twice: the
/// latest version's `last_seen` moves instead. The copy a change of ours saved
/// is stored, marked as that, and not reported as new.
pub fn store_fetched(
    app: &App,
    device_id: &str,
    kind: Kind,
    text: &str,
    origin: &str,
) -> AppResult<Stored> {
    match store_once(app, device_id, kind, text, origin) {
        // Somebody deleted the history while the same text was found in it. The
        // device still has it, and it was read just now: it is stored anew.
        Err(err) if err.code == "not_found" => store_once(app, device_id, kind, text, origin),
        stored => stored,
    }
}

fn store_once(
    app: &App,
    device_id: &str,
    kind: Kind,
    text: &str,
    origin: &str,
) -> AppResult<Stored> {
    let previous = latest(app, device_id, kind)?;
    let (id, new) = put(app, device_id, kind, text, origin, previous.as_ref())?;
    // The store knows the same configuration by its checksum. Whether its own
    // copy can still be read has to be asked: "unchanged" would otherwise be
    // said of a backup nobody can restore from, every night anew.
    if !new
        && let Err(err) = app.store().config_get(id)
        && err.code != "not_found"
    {
        tracing::warn!(%err, version = id, "a stored configuration was damaged and is written anew from what the device has");
        db::rewrite(app.store(), id, text)?;
    }
    db::seen(app.store(), id, now_ms(), text.len() as u64)?;
    // Whatever was deleted after it: this is what the device has now.
    db::current(app.store(), id)?;

    if new
        && kind == Kind::Startup
        && let Some(before) = &previous
        && let Some(change_id) = saved_from(app, device_id, text, before)?
    {
        db::record_save(app.store(), id, &change_id, None)?;
        let version = get(app, id)?;
        app.publish(
            "config.saved",
            &json!({
                "device_id": device_id, "name": device_name(app, device_id),
                "version_id": version.id, "change_id": change_id,
            }),
        );
        // Retention follows an announcement, and this version gets none.
        let keep = ConfigSettings::load(app).keep_versions;
        prune(app, device_id, kind.as_str(), keep)?;
        return Ok(Stored {
            version,
            previous: None,
            new: false,
            saved_copy: true,
        });
    }
    Ok(Stored {
        version: get(app, id)?,
        previous: previous.filter(|_| new),
        new,
        saved_copy: false,
    })
}

// ------------------------------------------------------------------ pinning

pub fn pin(app: &App, version_id: i64, reason: &str) -> AppResult<ConfigVersion> {
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.is_empty() {
        return Err(AppError::invalid(
            "say why the version is pinned: the reason is shown next to it and is what a later unpin refers to",
        ));
    }
    let version = get(app, version_id)?;
    // Deleted since it was looked at: nobody is told that it is kept.
    if !db::pin(app.store(), version_id, &reason, now_ms())? {
        return Err(not_found(version_id));
    }
    app.audit(
        "config.pin",
        Some(&version.device_id),
        format!(
            "Pinned {} of `{}`: {reason}",
            version.called(),
            device_name(app, &version.device_id)
        ),
        json!({"version_id": version_id, "number": version.number, "kind": version.kind, "reason": reason}),
    );
    announce_pin(app, &version, true);
    get(app, version_id)
}

/// Remove the pin with this `reason`, or every pin of the version.
pub fn unpin(app: &App, version_id: i64, reason: Option<&str>) -> AppResult<ConfigVersion> {
    let version = get(app, version_id)?;
    let reason = reason.map(|reason| reason.split_whitespace().collect::<Vec<_>>().join(" "));
    db::unpin(app.store(), version_id, reason.as_deref())?;
    let version_now = get(app, version_id)?;
    if version.pin_reasons != version_now.pin_reasons {
        app.audit(
            "config.unpin",
            Some(&version.device_id),
            format!(
                "Unpinned {} of `{}`{}",
                version.called(),
                device_name(app, &version.device_id),
                match &reason {
                    Some(reason) => format!(": {reason}"),
                    None => String::new(),
                }
            ),
            json!({"version_id": version_id, "number": version.number, "kind": version.kind, "reason": reason}),
        );
    }
    if version.pinned != version_now.pinned {
        announce_pin(app, &version_now, false);
    }
    Ok(version_now)
}

fn announce_pin(app: &App, version: &ConfigVersion, pinned: bool) {
    app.publish(
        "config.pinned",
        &json!({"version_id": version.id, "device_id": version.device_id, "pinned": pinned}),
    );
}

// --------------------------------------------------------- delete, retention

/// A version that was deleted, or would be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Gone {
    pub id: i64,
    pub number: u32,
    pub kind: String,
    pub lines: u32,
    pub first_seen: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Deleted {
    /// How many went; with `dry_run`, how many would.
    pub deleted: usize,
    /// Versions that were meant but stay because they are pinned.
    pub kept_pinned: Vec<i64>,
    /// Versions that were meant but stay because they are the newest of their
    /// kind: what the next backup is compared with.
    pub kept_newest: Vec<i64>,
    /// What went, or would go: oldest first, kind by kind.
    pub versions: Vec<Gone>,
    /// Nothing was deleted: this is what would happen.
    pub dry_run: bool,
}

/// What is to be deleted of a device's history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    /// Everything, the newest version included: the history starts over.
    /// Where a pinned version stays it does not start over, and the newest
    /// one stays as well.
    Everything,
    /// What had been replaced by the given time. What was in force after it
    /// can still be looked up.
    ReplacedBefore(i64),
}

fn device_name(app: &App, device_id: &str) -> String {
    inventory::get(app, device_id).map_or_else(|_| device_id.to_string(), |device| device.name)
}

/// `1 to 4, 7`: numbers in ascending order, runs folded.
fn numbers(sorted: &[u32]) -> String {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for number in sorted {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == *number => *last = *number,
            _ => runs.push((*number, *number)),
        }
    }
    runs.into_iter()
        .map(|(first, last)| match last - first {
            0 => first.to_string(),
            1 => format!("{first}, {last}"),
            _ => format!("{first} to {last}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// `version 3 of the running-config and versions 1 to 4 of the startup-config`.
fn named(versions: &[&Gone]) -> String {
    [Kind::Running, Kind::Startup]
        .iter()
        .filter_map(|kind| {
            let mut of_kind: Vec<u32> = versions
                .iter()
                .filter(|version| version.kind == kind.as_str())
                .map(|version| version.number)
                .collect();
            of_kind.sort_unstable();
            let word = match of_kind.len() {
                0 => return None,
                1 => "version",
                _ => "versions",
            };
            Some(format!(
                "{word} {} of the {}",
                numbers(&of_kind),
                kind.label()
            ))
        })
        .collect::<Vec<_>>()
        .join(" and ")
}

/// Remove `rows`, except pinned ones and the newest of each history. With
/// `whole`, `rows` are all there is of it, and the newest goes along unless
/// an older one stays. With `dry_run` only say what would go.
fn remove(app: &App, rows: Vec<db::VersionRow>, whole: bool, dry_run: bool) -> AppResult<Deleted> {
    let mut result = Deleted {
        dry_run,
        ..Deleted::default()
    };
    // A pinned version of last spring that is left alone would be taken for
    // what the device has now, by the search, by the rules and by the drift.
    let kept: HashSet<String> = rows
        .iter()
        .filter(|row| !row.pins.is_empty())
        .map(|row| row.kind.clone())
        .collect();
    let mut newest: HashMap<(String, String), Option<i64>> = HashMap::new();
    let mut by_device: BTreeMap<String, Vec<Gone>> = BTreeMap::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for row in rows {
        if !seen.insert(row.id) {
            continue;
        }
        if !row.pins.is_empty() {
            result.kept_pinned.push(row.id);
            continue;
        }
        if !whole || kept.contains(&row.kind) {
            let history = (row.device_id.clone(), row.kind.clone());
            let newest = match newest.get(&history) {
                Some(id) => *id,
                None => {
                    let id = db::newest(app.store(), &row.device_id, &row.kind, 1)?
                        .first()
                        .map(|row| row.id);
                    newest.insert(history, id);
                    id
                }
            };
            if newest == Some(row.id) {
                result.kept_newest.push(row.id);
                continue;
            }
        }
        // Numbered before it goes: afterwards nobody could tell there had been one.
        let version = from_row(app, row)?;
        by_device
            .entry(version.device_id.clone())
            .or_default()
            .push(Gone {
                id: version.id,
                number: version.number,
                kind: version.kind,
                lines: version.lines,
                first_seen: version.first_seen,
            });
    }
    for versions in by_device.values_mut() {
        versions.sort_by(|a, b| a.kind.cmp(&b.kind).then(a.id.cmp(&b.id)));
    }
    if !dry_run {
        let ids: Vec<i64> = by_device.values().flatten().map(|gone| gone.id).collect();
        let went: HashSet<i64> = db::delete(app.store(), &ids)?.into_iter().collect();
        // Pinned since it was chosen, the newest beside one that was, or taken
        // by somebody else: none of them was deleted here.
        for id in ids.into_iter().filter(|id| !went.contains(id)) {
            match db::version(app.store(), id)? {
                Some(row) if row.pins.is_empty() => result.kept_newest.push(id),
                Some(_) => result.kept_pinned.push(id),
                None => {}
            }
        }
        for versions in by_device.values_mut() {
            versions.retain(|gone| went.contains(&gone.id));
        }
        by_device.retain(|_, versions| !versions.is_empty());
        announce_deleted(app, &by_device);
    }
    result.versions = by_device.into_values().flatten().collect();
    result.deleted = result.versions.len();
    Ok(result)
}

fn announce_deleted(app: &App, by_device: &BTreeMap<String, Vec<Gone>>) {
    for (device_id, versions) in by_device {
        let ids: Vec<i64> = versions.iter().map(|version| version.id).collect();
        app.audit(
            "config.delete",
            Some(device_id),
            format!(
                "Deleted {} of `{}`",
                named(&versions.iter().collect::<Vec<_>>()),
                device_name(app, device_id)
            ),
            json!({"version_ids": ids, "versions": versions}),
        );
    }
    if !by_device.is_empty() {
        let device_ids: Vec<&String> = by_device.keys().collect();
        let version_ids: Vec<i64> = by_device
            .values()
            .flatten()
            .map(|version| version.id)
            .collect();
        app.publish(
            "config.deleted",
            &json!({"device_ids": device_ids, "version_ids": version_ids}),
        );
    }
}

/// Delete the named versions, except pinned ones and the newest of a history.
/// An unknown id refuses the whole request before anything is removed.
pub fn delete_versions(app: &App, ids: &[i64], dry_run: bool) -> AppResult<Deleted> {
    let rows = ids
        .iter()
        .map(|id| db::version(app.store(), *id)?.ok_or_else(|| not_found(*id)))
        .collect::<AppResult<Vec<_>>>()?;
    remove(app, rows, false, dry_run)
}

/// Delete stored versions of a device, of one kind or of both, except pinned ones.
pub fn delete_of_device(
    app: &App,
    device_id: &str,
    kind: Option<Kind>,
    which: Which,
    dry_run: bool,
) -> AppResult<Deleted> {
    let mut rows = db::of_device(app.store(), device_id, kind.map(Kind::as_str))?;
    if let Which::ReplacedBefore(before) = which {
        let now = now_ms();
        let mut old = Vec::new();
        // When the last version looked at ended, per kind. Ids say what came
        // after what; the dates of an hour in which the clock was wrong do not,
        // and must not take a version away that was in force yesterday.
        let mut until: HashMap<String, i64> = HashMap::new();
        for row in rows {
            let Some(replaced_at) = db::neighbours(app.store(), &row)?.replaced_at else {
                continue;
            };
            // It was there when it was last seen, whatever date its successor has.
            let ended = replaced_at
                .max(row.taken_at)
                .max(row.last_seen.unwrap_or(row.taken_at));
            let reached = until.entry(row.kind.clone()).or_insert(i64::MIN);
            // A date that is yet to come is wrong and says nothing about the next one.
            if ended <= now {
                *reached = ended.max(*reached);
            }
            if ended.max(*reached) <= before {
                old.push(row);
            }
        }
        rows = old;
    }
    remove(app, rows, which == Which::Everything, dry_run)
}

/// Apply retention to one history: keep the newest `keep` versions and
/// whatever is pinned. Returns how many versions were removed.
pub fn prune(app: &App, device_id: &str, kind: &str, keep: u32) -> AppResult<usize> {
    let expired = db::expired(app.store(), device_id, kind, keep.max(1))?;
    if expired.is_empty() {
        return Ok(0);
    }
    // Numbers are given before anything goes, so that the next one is right.
    db::number(app.store(), device_id)?;
    let removed = db::delete(app.store(), &expired)?.len();
    tracing::debug!(
        device_id,
        kind,
        removed,
        "pruned old configuration versions"
    );
    Ok(removed)
}

/// Apply retention everywhere (after `keep_versions` was lowered).
pub fn prune_all(app: &App) -> AppResult<usize> {
    let keep = ConfigSettings::load(app).keep_versions;
    let mut removed = 0;
    for (device_id, kind) in db::crowded(app.store(), keep)? {
        removed += prune(app, &device_id, &kind, keep)?;
    }
    Ok(removed)
}

// ----------------------------------------------------------------------- rpc

#[derive(Deserialize)]
struct VersionsParams {
    device_id: Option<String>,
    kind: Option<Kind>,
    limit: Option<usize>,
    before_id: Option<i64>,
    version_ids: Option<Vec<i64>>,
}

/// The most versions one `config.versions` answers with.
const MOST_VERSIONS: usize = 500;

#[derive(Deserialize)]
struct GetParams {
    version_id: i64,
    redact: Option<bool>,
}

#[derive(Deserialize)]
struct LatestParams {
    device_id: String,
    kind: Option<Kind>,
    redact: Option<bool>,
}

/// A version with its text, as `config.get` and `config.latest` return it.
#[derive(Serialize)]
pub struct ConfigText {
    pub version: ConfigVersion,
    pub text: String,
    pub redacted: bool,
}

/// A misspelt limit is refused: passed over, it would leave a request to
/// delete everything a device has.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeleteParams {
    device_id: Option<String>,
    version_ids: Option<Vec<i64>>,
    kind: Option<Kind>,
    replaced_before: Option<i64>,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Deserialize)]
struct PinParams {
    version_id: i64,
    reason: String,
}

#[derive(Deserialize)]
struct UnpinParams {
    version_id: i64,
    reason: Option<String>,
}

/// Record that someone asked to see a configuration with its secrets.
pub(crate) fn audit_unredacted(
    app: &App,
    device_id: &str,
    device_name: &str,
    detail: serde_json::Value,
) {
    app.audit(
        "config.view_unredacted",
        Some(device_id),
        format!("Viewed unredacted configuration of `{device_name}`"),
        detail,
    );
}

/// The text of a version as it may be shown: redacted unless asked otherwise,
/// and audited when it is not.
fn present(app: &App, version: ConfigVersion, text: String, redact: bool) -> ConfigText {
    // Should the device be gone while its snapshot is not, the built-in rules still apply.
    let target = scope::target(app, &version.device_id).ok();
    let text = if redact {
        let profile = target.as_ref().map_or("", |target| target.profile.as_str());
        Redaction::for_profiles(app, [profile]).text(&text)
    } else {
        let name = target
            .as_ref()
            .map_or(version.device_id.as_str(), |target| {
                target.device.name.as_str()
            });
        audit_unredacted(
            app,
            &version.device_id,
            name,
            json!({"version_id": version.id, "kind": version.kind}),
        );
        text
    };
    ConfigText {
        version,
        text,
        redacted: redact,
    }
}

pub(crate) fn register(router: &mut Router) {
    router.add(
        "config.versions",
        |app: App, params: VersionsParams| async move {
            let rows = match (params.device_id, params.version_ids) {
                (Some(device_id), None) => {
                    let device = inventory::find(&app, &device_id)?;
                    db::page(
                        app.store(),
                        &device.id,
                        params.kind.unwrap_or_default().as_str(),
                        params.before_id,
                        params.limit.unwrap_or(50).clamp(1, MOST_VERSIONS),
                    )?
                }
                // For whoever holds ids: a change names the versions before and
                // after it. One that has gone since is left out.
                (None, Some(ids)) if ids.len() <= MOST_VERSIONS => {
                    let mut rows = Vec::new();
                    for id in ids {
                        rows.extend(db::version(app.store(), id)?);
                    }
                    rows
                }
                (None, Some(_)) => {
                    return Err(AppError::invalid(format!(
                        "`version_ids` names more than {MOST_VERSIONS} versions; ask in parts"
                    )));
                }
                _ => {
                    return Err(AppError::invalid(
                        "say whose versions: either `device_id` (its history, newest first) or `version_ids`",
                    ));
                }
            };
            let (mut versions, later) = {
                let app = app.clone();
                blocking(move || with_deltas(&app, rows)).await?
            };
            count_later(&app, later);
            name_changes(&app, &mut versions).await?;
            Ok(versions)
        },
    );

    router.add("config.get", |app: App, params: GetParams| async move {
        let (version, text) = read(&app, params.version_id)?;
        Ok(present(&app, version, text, params.redact.unwrap_or(true)))
    });

    router.add(
        "config.latest",
        |app: App, params: LatestParams| async move {
            let device = inventory::find(&app, &params.device_id)?;
            let version = require_latest(
                &app,
                &device.name,
                &device.id,
                params.kind.unwrap_or_default(),
            )?;
            let (version, text) = read(&app, version.id)?;
            Ok(present(&app, version, text, params.redact.unwrap_or(true)))
        },
    );

    router.add("config.delete", |app: App, params: DeleteParams| async move {
        match (params.device_id, params.version_ids) {
            (Some(device_id), None) => {
                let device = inventory::find(&app, &device_id)?;
                let which = params
                    .replaced_before
                    .map_or(Which::Everything, Which::ReplacedBefore);
                blocking(move || {
                    delete_of_device(&app, &device.id, params.kind, which, params.dry_run)
                })
                .await
            }
            (None, Some(ids))
                if !ids.is_empty()
                    && params.kind.is_none()
                    && params.replaced_before.is_none() =>
            {
                blocking(move || delete_versions(&app, &ids, params.dry_run)).await
            }
            _ => Err(AppError::invalid(
                "name what to delete: either `device_id` (every stored version of that device, or with `kind` and `replaced_before` part of its history) or `version_ids`",
            )),
        }
    });

    router.add("config.pin", |app: App, params: PinParams| async move {
        pin(&app, params.version_id, &params.reason)
    });

    router.add("config.unpin", |app: App, params: UnpinParams| async move {
        unpin(&app, params.version_id, params.reason.as_deref())
    });
}
