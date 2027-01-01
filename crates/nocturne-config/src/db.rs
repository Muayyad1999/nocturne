//! Storage that is this feature's own.
//!
//! Configuration snapshots live in the core's `configs` table and are written
//! through `store.config_insert` (the change pipeline stores its pre- and
//! post-change snapshots the same way). What that table has no column for —
//! when a version was last seen unchanged, its size, why it is pinned, which
//! number it has in its own history — is kept beside it, keyed by the version
//! id. Compliance runs get tables of their own because a run is one finding
//! per device and rule, and the results screen filters and pages through them.
//!
//! The change pipeline writes versions without asking this feature, so a row
//! of `configs` may have nothing beside it yet. Whoever reads one fills in
//! what is missing: [`number`] for the number, `versions::from_row` for the
//! size, `versions::with_deltas` for the lines it changed.
//!
//! This is also the one place that queries `configs` directly, for what the
//! store does not offer: paging, the previous version, and removing single
//! versions (retention, `config.delete`).

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use nocturne_app::AppResult;
use nocturne_app::model::collections;
use nocturne_app::store::Store;
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS config_meta (
    version_id INTEGER PRIMARY KEY,
    last_seen  INTEGER NOT NULL,
    bytes      INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS config_pins (
    version_id INTEGER NOT NULL,
    reason     TEXT NOT NULL,
    pinned_at  INTEGER NOT NULL,
    PRIMARY KEY (version_id, reason)
) WITHOUT ROWID;
-- What a person calls a version: “version 3 of SW1”. Counted per device and
-- kind and never given twice, so the number written into a ticket names the
-- same text after older versions have gone. `config_counters` remembers the
-- last one given for as long as the device exists.
CREATE TABLE IF NOT EXISTS config_numbers (
    version_id INTEGER PRIMARY KEY,
    number     INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS config_counters (
    device_id TEXT NOT NULL,
    kind      TEXT NOT NULL,
    last      INTEGER NOT NULL,
    PRIMARY KEY (device_id, kind)
) WITHOUT ROWID;
-- How many lines a version added and removed against the version before it.
-- `against_id` says which one that was: once it has been deleted the counts
-- are about a text nobody can see any more, and are made again.
CREATE TABLE IF NOT EXISTS config_deltas (
    version_id INTEGER PRIMARY KEY,
    against_id INTEGER NOT NULL,
    added      INTEGER NOT NULL,
    removed    INTEGER NOT NULL
);
-- When a version stopped being the newest, for those whose successor has been
-- deleted. For every other version that is when its successor came.
CREATE TABLE IF NOT EXISTS config_spans (
    version_id  INTEGER PRIMARY KEY,
    replaced_at INTEGER NOT NULL
);
-- Saved configurations that hold what a change of ours left. `by_change` is
-- NULL until the change has been asked whether it saved them itself.
CREATE TABLE IF NOT EXISTS config_saves (
    version_id INTEGER PRIMARY KEY,
    change_id  TEXT NOT NULL,
    by_change  INTEGER
);
CREATE TABLE IF NOT EXISTS compliance_runs (
    seq          INTEGER PRIMARY KEY AUTOINCREMENT,
    id           TEXT NOT NULL UNIQUE,
    at           INTEGER NOT NULL,
    summary      TEXT NOT NULL,
    has_findings INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE IF NOT EXISTS compliance_findings (
    run_seq   INTEGER NOT NULL,
    seq       INTEGER NOT NULL,
    device_id TEXT NOT NULL,
    policy_id TEXT NOT NULL,
    rule_id   TEXT NOT NULL,
    status    TEXT NOT NULL,
    severity  TEXT NOT NULL,
    body      TEXT NOT NULL,
    PRIMARY KEY (run_seq, seq)
) WITHOUT ROWID;
";

pub(crate) fn init(store: &Store) -> AppResult<()> {
    store.with(|conn| conn.execute_batch(SCHEMA))
}

// ------------------------------------------------------------------ versions

/// A row of `configs` with this feature's metadata joined on.
#[derive(Clone, Debug)]
pub(crate) struct VersionRow {
    pub id: i64,
    pub device_id: String,
    pub kind: String,
    pub sha256: String,
    pub lines: u32,
    pub taken_at: i64,
    pub source: String,
    pub note: String,
    /// `None` for a version this feature has not looked at yet (stored by the change pipeline).
    pub last_seen: Option<i64>,
    pub bytes: Option<u64>,
    /// Its number in its own history; `None` until [`number`] has given it one.
    pub number: Option<u32>,
    /// `(against_id, added, removed)` as last counted.
    pub delta: Option<(i64, u32, u32)>,
    /// The change of ours whose result this saved configuration holds, and
    /// whether that change saved it itself (`None`: not asked yet).
    pub save: Option<(String, Option<bool>)>,
    pub pins: Vec<String>,
}

const VERSION_SELECT: &str = "
    SELECT c.id, c.device_id, c.kind, c.sha256, c.lines, c.taken_at, c.source, c.note, m.last_seen, m.bytes,
           (SELECT group_concat(p.reason, char(10)) FROM config_pins p WHERE p.version_id = c.id),
           n.number, d.against_id, d.added, d.removed, s.change_id, s.by_change
    FROM configs c
    LEFT JOIN config_meta m ON m.version_id = c.id
    LEFT JOIN config_numbers n ON n.version_id = c.id
    LEFT JOIN config_deltas d ON d.version_id = c.id
    LEFT JOIN config_saves s ON s.version_id = c.id";

fn version_row(row: &Row<'_>) -> rusqlite::Result<VersionRow> {
    let pins: Option<String> = row.get(10)?;
    let mut pins: Vec<String> = pins
        .map(|joined| joined.lines().map(str::to_string).collect())
        .unwrap_or_default();
    pins.sort();
    Ok(VersionRow {
        id: row.get(0)?,
        device_id: row.get(1)?,
        kind: row.get(2)?,
        sha256: row.get(3)?,
        lines: row.get(4)?,
        taken_at: row.get(5)?,
        source: row.get(6)?,
        note: row.get(7)?,
        last_seen: row.get(8)?,
        // SQLite has no unsigned integers: a size is stored as the i64 it fits in.
        bytes: row.get::<_, Option<i64>>(9)?.map(|bytes| bytes as u64),
        number: row.get(11)?,
        delta: match row.get(12)? {
            Some(against_id) => Some((against_id, row.get(13)?, row.get(14)?)),
            None => None,
        },
        save: match row.get(15)? {
            Some(change_id) => Some((change_id, row.get(16)?)),
            None => None,
        },
        pins,
    })
}

pub(crate) fn version(store: &Store, id: i64) -> AppResult<Option<VersionRow>> {
    store.with(|conn| {
        conn.query_row(
            &format!("{VERSION_SELECT} WHERE c.id = ?1"),
            params![id],
            version_row,
        )
        .optional()
    })
}

/// Note that a version is what the device has now, whatever has been deleted
/// since it was first seen.
pub(crate) fn current(store: &Store, version_id: i64) -> AppResult<()> {
    store.with(|conn| {
        conn.execute(
            "DELETE FROM config_spans WHERE version_id = ?1",
            params![version_id],
        )
    })?;
    Ok(())
}

/// Give every version of `device_id` that has none yet its number, in the
/// order they were stored.
///
/// Numbering is not done where versions are stored, because the change
/// pipeline stores its own without this feature knowing. It has to happen
/// before any of a device's versions is removed: afterwards nobody could tell
/// that there had been one.
pub(crate) fn number(store: &Store, device_id: &str) -> AppResult<()> {
    store.transaction(|tx| {
        tx.execute(
            "INSERT INTO config_numbers (version_id, number)
             SELECT c.id,
                    COALESCE((SELECT k.last FROM config_counters k WHERE k.device_id = c.device_id AND k.kind = c.kind), 0)
                    + ROW_NUMBER() OVER (PARTITION BY c.kind ORDER BY c.id)
             FROM configs c
             WHERE c.device_id = ?1 AND NOT EXISTS (SELECT 1 FROM config_numbers n WHERE n.version_id = c.id)",
            params![device_id],
        )?;
        tx.execute(
            "INSERT INTO config_counters (device_id, kind, last)
             SELECT c.device_id, c.kind, MAX(n.number)
             FROM configs c JOIN config_numbers n ON n.version_id = c.id
             WHERE c.device_id = ?1 GROUP BY c.device_id, c.kind
             ON CONFLICT (device_id, kind) DO UPDATE SET last = MAX(last, excluded.last)",
            params![device_id],
        )?;
        Ok(())
    })
}

/// The kept neighbours of a version in its own history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Neighbours {
    /// The version before it that is still stored.
    pub previous: Option<i64>,
    /// When it stopped being the newest; `None` while it is.
    pub replaced_at: Option<i64>,
}

pub(crate) fn neighbours(store: &Store, row: &VersionRow) -> AppResult<Neighbours> {
    store.with(|conn| {
        let previous = conn
            .prepare_cached(
                "SELECT id FROM configs WHERE device_id = ?1 AND kind = ?2 AND id < ?3 ORDER BY id DESC LIMIT 1",
            )?
            .query_row(params![row.device_id, row.kind, row.id], |found| found.get(0))
            .optional()?;
        // What was written down when the successor was deleted is the truth;
        // the version that follows now came later.
        let replaced_at = conn
            .prepare_cached(
                "SELECT COALESCE(
                    (SELECT replaced_at FROM config_spans WHERE version_id = ?3),
                    (SELECT taken_at FROM configs WHERE device_id = ?1 AND kind = ?2 AND id > ?3 ORDER BY id LIMIT 1))",
            )?
            .query_row(params![row.device_id, row.kind, row.id], |found| found.get(0))?;
        Ok(Neighbours {
            previous,
            replaced_at,
        })
    })
}

/// Note how many lines a version added and removed against `against_id`.
pub(crate) fn record_delta(
    store: &Store,
    version_id: i64,
    against_id: i64,
    added: u32,
    removed: u32,
) -> AppResult<()> {
    store.with(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO config_deltas (version_id, against_id, added, removed) VALUES (?1, ?2, ?3, ?4)",
            params![version_id, against_id, added, removed],
        )
    })?;
    Ok(())
}

/// Note that a saved configuration holds what a change of ours left, and what
/// that change says of having saved it (`None`: it has not been asked).
pub(crate) fn record_save(
    store: &Store,
    version_id: i64,
    change_id: &str,
    by_change: Option<bool>,
) -> AppResult<()> {
    store.with(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO config_saves (version_id, change_id, by_change) VALUES (?1, ?2, ?3)",
            params![version_id, change_id, by_change],
        )
    })?;
    Ok(())
}

/// Versions of one device and kind, newest first, starting below `before_id`.
pub(crate) fn page(
    store: &Store,
    device_id: &str,
    kind: &str,
    before_id: Option<i64>,
    limit: usize,
) -> AppResult<Vec<VersionRow>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(&format!(
            "{VERSION_SELECT} WHERE c.device_id = ?1 AND c.kind = ?2 AND (?3 IS NULL OR c.id < ?3)
             ORDER BY c.id DESC LIMIT ?4"
        ))?;
        let rows = statement.query_map(
            params![device_id, kind, before_id, limit as i64],
            version_row,
        )?;
        rows.collect()
    })
}

fn newest_on(
    conn: &Connection,
    device_id: &str,
    kind: &str,
    count: usize,
) -> rusqlite::Result<Vec<VersionRow>> {
    // By the order they were stored in, not by their dates: a version taken while
    // the clock was a year ahead would be the newest one for a year.
    let mut statement = conn.prepare_cached(&format!(
        "{VERSION_SELECT} WHERE c.device_id = ?1 AND c.kind = ?2 ORDER BY c.id DESC LIMIT ?3"
    ))?;
    let rows = statement.query_map(params![device_id, kind, count as i64], version_row)?;
    rows.collect()
}

/// The newest `count` versions of one device and kind, newest first.
pub(crate) fn newest(
    store: &Store,
    device_id: &str,
    kind: &str,
    count: usize,
) -> AppResult<Vec<VersionRow>> {
    store.with(|conn| newest_on(conn, device_id, kind, count))
}

/// The latest version of each of `device_ids` (those that have one), in that order.
pub(crate) fn latest_of_each(
    store: &Store,
    device_ids: &[&str],
    kind: &str,
) -> AppResult<Vec<VersionRow>> {
    store.with(|conn| {
        let mut latest = Vec::new();
        for device_id in device_ids {
            latest.extend(newest_on(conn, device_id, kind, 1)?);
        }
        Ok(latest)
    })
}

/// How many versions every device has, per kind: `(device_id, kind, count)`.
pub(crate) fn counts(store: &Store) -> AppResult<Vec<(String, String, u64)>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT device_id, kind, COUNT(*) FROM configs GROUP BY device_id, kind",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, i64>(2)? as u64))
        })?;
        rows.collect()
    })
}

/// The number of the last version every history has had, stored or not:
/// `(device_id, kind, number)`.
pub(crate) fn counters(store: &Store) -> AppResult<Vec<(String, String, u32)>> {
    store.with(|conn| {
        let mut statement =
            conn.prepare_cached("SELECT device_id, kind, last FROM config_counters")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
        rows.collect()
    })
}

/// Note that a version was seen (again) at `seen`, and how large its text is.
pub(crate) fn seen(store: &Store, version_id: i64, seen: i64, bytes: u64) -> AppResult<()> {
    store.with(|conn| {
        // Not the later of the two: seen once while the clock was a year ahead,
        // a version would look freshly read for a year.
        conn.execute(
            "INSERT INTO config_meta (version_id, last_seen, bytes) VALUES (?1, ?2, ?3)
             ON CONFLICT (version_id) DO UPDATE SET last_seen = excluded.last_seen, bytes = excluded.bytes",
            params![version_id, seen, bytes as i64],
        )
    })?;
    Ok(())
}

/// Note how large the text of a version is that was stored without this
/// feature knowing, at `taken_at`. A backup may have seen it meanwhile.
pub(crate) fn measured(store: &Store, version_id: i64, taken_at: i64, bytes: u64) -> AppResult<()> {
    store.with(|conn| {
        conn.execute(
            "INSERT OR IGNORE INTO config_meta (version_id, last_seen, bytes) VALUES (?1, ?2, ?3)",
            params![version_id, taken_at, bytes as i64],
        )
    })?;
    Ok(())
}

/// Store the text of a version once more, as the newest one of its history.
/// `None` when the version has gone.
pub(crate) fn again(
    store: &Store,
    version_id: i64,
    at: i64,
    source: &str,
) -> AppResult<Option<i64>> {
    store.with(|conn| {
        let stored = conn.execute(
            "INSERT INTO configs (device_id, kind, sha256, content, lines, taken_at, source, note)
             SELECT device_id, kind, sha256, content, lines, ?2, ?3, '' FROM configs WHERE id = ?1",
            params![version_id, at, source],
        )?;
        Ok((stored > 0).then(|| conn.last_insert_rowid()))
    })
}

/// Write the text of a version anew, packed the way the store packs it: what
/// was stored can no longer be read, and the same text has just been fetched.
pub(crate) fn rewrite(store: &Store, version_id: i64, text: &str) -> AppResult<()> {
    let mut packed = ZlibEncoder::new(Vec::new(), Compression::default());
    packed.write_all(text.as_bytes())?;
    let packed = packed.finish()?;
    store.with(|conn| {
        conn.execute(
            "UPDATE configs SET content = ?2 WHERE id = ?1",
            params![version_id, packed],
        )
    })?;
    Ok(())
}

/// Pin a version, and say whether it is there to be pinned: a deletion may have
/// taken it a moment ago, and a pin on nothing would keep nothing.
pub(crate) fn pin(store: &Store, version_id: i64, reason: &str, at: i64) -> AppResult<bool> {
    store.transaction(|tx| {
        tx.execute(
            "INSERT OR IGNORE INTO config_pins (version_id, reason, pinned_at)
             SELECT id, ?2, ?3 FROM configs WHERE id = ?1",
            params![version_id, reason, at],
        )?;
        tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM config_pins WHERE version_id = ?1 AND reason = ?2)",
            params![version_id, reason],
            |row| row.get(0),
        )
    })
}

/// Remove one pin of a version, or all of them. Returns how many were removed.
pub(crate) fn unpin(store: &Store, version_id: i64, reason: Option<&str>) -> AppResult<usize> {
    store.with(|conn| {
        conn.execute(
            "DELETE FROM config_pins WHERE version_id = ?1 AND (?2 IS NULL OR reason = ?2)",
            params![version_id, reason],
        )
    })
}

/// Ids of the versions of one device and kind that retention may remove:
/// everything older than the newest `keep` that is not pinned.
pub(crate) fn expired(
    store: &Store,
    device_id: &str,
    kind: &str,
    keep: u32,
) -> AppResult<Vec<i64>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT c.id FROM configs c
             WHERE c.device_id = ?1 AND c.kind = ?2
               AND c.id NOT IN (
                   SELECT k.id FROM configs k WHERE k.device_id = ?1 AND k.kind = ?2
                   ORDER BY k.id DESC LIMIT ?3
               )
               AND NOT EXISTS (SELECT 1 FROM config_pins p WHERE p.version_id = c.id)
             ORDER BY c.id",
        )?;
        let rows = statement.query_map(params![device_id, kind, keep], |row| row.get(0))?;
        rows.collect()
    })
}

/// `(device_id, kind)` of every history longer than `keep`.
pub(crate) fn crowded(store: &Store, keep: u32) -> AppResult<Vec<(String, String)>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT device_id, kind FROM configs GROUP BY device_id, kind HAVING COUNT(*) > ?1",
        )?;
        let rows = statement.query_map(params![keep], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    })
}

/// Every version of a device, of one kind or of both, oldest first.
pub(crate) fn of_device(
    store: &Store,
    device_id: &str,
    kind: Option<&str>,
) -> AppResult<Vec<VersionRow>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(&format!(
            "{VERSION_SELECT} WHERE c.device_id = ?1 AND (?2 IS NULL OR c.kind = ?2) ORDER BY c.id"
        ))?;
        let rows = statement.query_map(params![device_id, kind], version_row)?;
        rows.collect()
    })
}

/// The tables that say something about one version, by its id.
const BESIDE: [&str; 6] = [
    "config_meta",
    "config_pins",
    "config_numbers",
    "config_deltas",
    "config_spans",
    "config_saves",
];

/// Remove versions and everything recorded about them, and say which went.
///
/// One that is pinned stays, although nobody names a pinned one here: between
/// the choice and this moment a change may have begun, and pinned what it
/// needs for its way back. And as long as anything of a history stays, its
/// newest version does: an older one left alone would be taken for what the
/// device has now.
pub(crate) fn delete(store: &Store, ids: &[i64]) -> AppResult<Vec<i64>> {
    // The end of a version is when its successor came, and that is about to be
    // forgotten: keep it for the version that stays before each one that goes.
    // Oldest first, and never overwritten, so that of several that go in a row
    // the first one, which is the one that ended it, counts.
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    store.transaction(|tx| {
        let mut removed = Vec::with_capacity(ids.len());
        // The newest of each history goes last, when it is known what stays.
        let (newest, older): (Vec<i64>, Vec<i64>) = {
            let mut is_newest = tx.prepare(
                "SELECT c.id = (SELECT k.id FROM configs k WHERE k.device_id = c.device_id AND k.kind = c.kind
                                ORDER BY k.id DESC LIMIT 1)
                 FROM configs c WHERE c.id = ?1",
            )?;
            let mut newest = Vec::new();
            let mut older = Vec::new();
            for id in ids {
                match is_newest.query_row(params![id], |row| row.get(0)).optional()? {
                    Some(true) => newest.push(id),
                    Some(false) => older.push(id),
                    None => {}
                }
            }
            (newest, older)
        };
        for id in older.iter().chain(&newest) {
            let others: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM configs c JOIN configs o
                     ON o.device_id = c.device_id AND o.kind = c.kind AND o.id <> c.id
                     WHERE c.id = ?1)",
                params![id],
                |row| row.get(0),
            )?;
            if newest.contains(id) && others {
                continue;
            }
            let goes: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM configs WHERE id = ?1)
                    AND NOT EXISTS (SELECT 1 FROM config_pins WHERE version_id = ?1)",
                params![id],
                |row| row.get(0),
            )?;
            if !goes {
                continue;
            }
            tx.execute(
                "INSERT OR IGNORE INTO config_spans (version_id, replaced_at)
                 SELECT p.id, c.taken_at FROM configs c
                 JOIN configs p ON p.id = (
                     SELECT MAX(b.id) FROM configs b
                     WHERE b.device_id = c.device_id AND b.kind = c.kind AND b.id < c.id)
                 WHERE c.id = ?1",
                params![id],
            )?;
            tx.execute("DELETE FROM configs WHERE id = ?1", params![id])?;
            removed.push(*id);
            for table in BESIDE {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE version_id = ?1"),
                    params![id],
                )?;
            }
        }
        Ok(removed)
    })
}

/// Drop metadata of versions that are gone (the inventory removes a deleted
/// device's snapshots itself).
pub(crate) fn sweep(store: &Store) -> AppResult<()> {
    store.transaction(|tx| {
        for table in BESIDE {
            tx.execute(
                &format!("DELETE FROM {table} WHERE version_id NOT IN (SELECT id FROM configs)"),
                [],
            )?;
        }
        // How far a device's versions were counted goes with the device, not
        // with its versions: when all of them have been deleted the next one
        // still gets a number nobody has written down for another text.
        tx.execute(
            "DELETE FROM config_counters WHERE device_id NOT IN (SELECT id FROM docs WHERE collection = ?1)",
            params![collections::DEVICES],
        )?;
        Ok(())
    })
}

// ---------------------------------------------------------------- compliance

#[derive(Clone, Debug)]
pub(crate) struct RunRow {
    pub seq: i64,
    pub id: String,
    pub at: i64,
    /// JSON of the run's summary.
    pub summary: String,
    pub has_findings: bool,
}

fn run_row(row: &Row<'_>) -> rusqlite::Result<RunRow> {
    Ok(RunRow {
        seq: row.get(0)?,
        id: row.get(1)?,
        at: row.get(2)?,
        summary: row.get(3)?,
        has_findings: row.get(4)?,
    })
}

/// One finding as stored: the columns it can be filtered by, and its JSON.
pub(crate) struct FindingRow {
    pub device_id: String,
    pub policy_id: String,
    pub rule_id: String,
    pub status: &'static str,
    pub severity: &'static str,
    pub body: String,
}

pub(crate) fn insert_run(
    store: &Store,
    id: &str,
    at: i64,
    summary: &str,
    findings: &[FindingRow],
) -> AppResult<()> {
    store.transaction(|tx| {
        tx.execute(
            "INSERT INTO compliance_runs (id, at, summary) VALUES (?1, ?2, ?3)",
            params![id, at, summary],
        )?;
        let run_seq = tx.last_insert_rowid();
        let mut statement = tx.prepare_cached(
            "INSERT INTO compliance_findings (run_seq, seq, device_id, policy_id, rule_id, status, severity, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for (seq, finding) in findings.iter().enumerate() {
            statement.execute(params![
                run_seq,
                seq as i64 + 1,
                finding.device_id,
                finding.policy_id,
                finding.rule_id,
                finding.status,
                finding.severity,
                finding.body
            ])?;
        }
        Ok(())
    })
}

/// A run by id, or the most recent one.
pub(crate) fn run(store: &Store, id: Option<&str>) -> AppResult<Option<RunRow>> {
    store.with(|conn| {
        conn.query_row(
            "SELECT seq, id, at, summary, has_findings FROM compliance_runs
             WHERE (?1 IS NULL OR id = ?1) ORDER BY seq DESC LIMIT 1",
            params![id],
            run_row,
        )
        .optional()
    })
}

/// Runs, newest first, starting below `before_seq`.
pub(crate) fn runs(store: &Store, before_seq: Option<i64>, limit: usize) -> AppResult<Vec<RunRow>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT seq, id, at, summary, has_findings FROM compliance_runs
             WHERE (?1 IS NULL OR seq < ?1) ORDER BY seq DESC LIMIT ?2",
        )?;
        let rows = statement.query_map(params![before_seq, limit as i64], run_row)?;
        rows.collect()
    })
}

#[derive(Clone, Debug, Default)]
pub(crate) struct FindingFilter {
    pub status: Option<String>,
    pub severity: Option<String>,
    pub device_id: Option<String>,
    pub policy_id: Option<String>,
    pub rule_id: Option<String>,
}

/// Findings of a run as `(seq, json)`, in the order they were produced, after `after_seq`.
pub(crate) fn findings(
    store: &Store,
    run_seq: i64,
    filter: &FindingFilter,
    after_seq: i64,
    limit: usize,
) -> AppResult<Vec<(i64, String)>> {
    let mut sql =
        String::from("SELECT seq, body FROM compliance_findings WHERE run_seq = ? AND seq > ?");
    let mut args: Vec<SqlValue> = vec![run_seq.into(), after_seq.into()];
    for (column, value) in [
        ("status", &filter.status),
        ("severity", &filter.severity),
        ("device_id", &filter.device_id),
        ("policy_id", &filter.policy_id),
        ("rule_id", &filter.rule_id),
    ] {
        if let Some(value) = value {
            sql.push_str(&format!(" AND {column} = ?"));
            args.push(value.clone().into());
        }
    }
    sql.push_str(" ORDER BY seq LIMIT ?");
    args.push((limit as i64).into());
    store.with(|conn| {
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(params_from_iter(args.iter()), |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        rows.collect()
    })
}

/// Keep the findings of the newest `keep_findings` runs and the summaries of
/// the newest `keep_runs`.
pub(crate) fn trim_runs(store: &Store, keep_findings: u32, keep_runs: u32) -> AppResult<()> {
    store.transaction(|tx| {
        let cutoff = |keep: u32| -> rusqlite::Result<Option<i64>> {
            tx.query_row(
                "SELECT seq FROM compliance_runs ORDER BY seq DESC LIMIT 1 OFFSET ?1",
                params![keep],
                |row| row.get(0),
            )
            .optional()
        };
        if let Some(oldest_without) = cutoff(keep_findings)? {
            tx.execute(
                "DELETE FROM compliance_findings WHERE run_seq <= ?1",
                params![oldest_without],
            )?;
            tx.execute(
                "UPDATE compliance_runs SET has_findings = 0 WHERE seq <= ?1",
                params![oldest_without],
            )?;
        }
        if let Some(oldest_gone) = cutoff(keep_runs)? {
            tx.execute(
                "DELETE FROM compliance_runs WHERE seq <= ?1",
                params![oldest_gone],
            )?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far_a_history_was_counted_is_forgotten_with_its_device_only() {
        let store = Store::in_memory().unwrap();
        init(&store).unwrap();
        let device = nocturne_app::model::Device {
            id: "kept".into(),
            ..Default::default()
        };
        store.put(collections::DEVICES, "kept", &device).unwrap();
        for device_id in ["kept", "removed"] {
            store
                .config_insert(device_id, "running", "one\n", "manual", "")
                .unwrap();
            number(&store, device_id).unwrap();
            store.config_delete_device(device_id).unwrap();
        }
        sweep(&store).unwrap();
        assert_eq!(
            counters(&store).unwrap(),
            [("kept".to_string(), "running".to_string(), 1)]
        );
    }

    #[test]
    fn a_version_pinned_since_it_was_chosen_stays() {
        let store = Store::in_memory().unwrap();
        init(&store).unwrap();
        let ids: Vec<i64> = ["one\n", "two\n", "three\n"]
            .iter()
            .map(|text| {
                let (stored, _) = store
                    .config_insert("sw1", "running", text, "manual", "")
                    .unwrap();
                stored.id
            })
            .collect();
        number(&store, "sw1").unwrap();
        let chosen = expired(&store, "sw1", "running", 1).unwrap();
        assert_eq!(chosen, ids[..2]);

        assert!(pin(&store, ids[0], "needed to roll back change 7", 1).unwrap());
        assert_eq!(delete(&store, &chosen).unwrap(), [ids[1]]);
        // The other way round: what has just gone cannot be kept any more, and is not said to be.
        assert!(!pin(&store, ids[1], "before the core swap", 1).unwrap());
        let kept = version(&store, ids[0]).unwrap().expect("it is still there");
        assert_eq!(kept.pins, ["needed to roll back change 7"]);
        assert_eq!(kept.number, Some(1));
        // Somebody else was quicker: nothing went by this hand.
        assert_eq!(delete(&store, &chosen).unwrap(), Vec::<i64>::new());
        // All of it was to go, and by now one version may not: then the newest stays as well.
        assert_eq!(delete(&store, &ids).unwrap(), Vec::<i64>::new());
        unpin(&store, ids[0], None).unwrap();
        assert_eq!(delete(&store, &ids).unwrap(), [ids[0], ids[2]]);
    }
}
