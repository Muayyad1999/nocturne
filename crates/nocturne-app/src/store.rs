//! Persistence: one SQLite file.
//!
//! Most of what Nocturne keeps — devices, credentials' metadata, changes,
//! playbooks, labs, conversations — is a few thousand small records at most,
//! so it lives in a single **document table** (`collection`, `id`, JSON body).
//! That keeps every feature module free of SQL and makes schema evolution a
//! matter of `#[serde(default)]`. Three things are too voluminous for that and
//! get purpose-built tables: metric **samples** (with roll-ups), the **log**
//! stream (syslog, traps, audit trail, events) and **config** snapshots
//! (compressed, de-duplicated by content hash). Secrets are stored encrypted
//! in their own table and only the [`Vault`](crate::vault::Vault) reads them.
//!
//! A commit is on the disk when it returns (WAL, `synchronous=FULL`) —
//! all but the monitor's samples, series and roll-ups, which its next poll
//! writes again ([`Store::samples_insert`]). Data that a newer schema is
//! about to upgrade is first copied beside the database
//! (`nocturne.db.schema-<n>`), so the build that wrote it can still be
//! pointed at it; the copy an upgrade makes replaces the earlier ones.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::clock::SLACK_MS;
use crate::error::{AppError, AppResult};
use crate::util::now_ms;

const SCHEMA: &[&str] = &[
    // v1
    "
    CREATE TABLE docs (
        collection TEXT NOT NULL,
        id         TEXT NOT NULL,
        body       TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (collection, id)
    ) WITHOUT ROWID;

    CREATE TABLE kv (
        key   TEXT PRIMARY KEY,
        value TEXT NOT NULL
    ) WITHOUT ROWID;

    CREATE TABLE secrets (
        id         TEXT PRIMARY KEY,
        nonce      BLOB NOT NULL,
        ciphertext BLOB NOT NULL,
        updated_at INTEGER NOT NULL
    ) WITHOUT ROWID;

    CREATE TABLE series (
        id        INTEGER PRIMARY KEY,
        device_id TEXT NOT NULL,
        metric    TEXT NOT NULL,
        instance  TEXT NOT NULL DEFAULT '',
        UNIQUE (device_id, metric, instance)
    );

    CREATE TABLE samples (
        series_id INTEGER NOT NULL,
        ts        INTEGER NOT NULL,
        value     REAL NOT NULL,
        PRIMARY KEY (series_id, ts)
    ) WITHOUT ROWID;

    CREATE TABLE rollups (
        series_id INTEGER NOT NULL,
        res       INTEGER NOT NULL,
        bucket    INTEGER NOT NULL,
        min       REAL NOT NULL,
        max       REAL NOT NULL,
        avg       REAL NOT NULL,
        count     INTEGER NOT NULL,
        PRIMARY KEY (series_id, res, bucket)
    ) WITHOUT ROWID;

    CREATE TABLE logs (
        id        INTEGER PRIMARY KEY AUTOINCREMENT,
        ts        INTEGER NOT NULL,
        stream    TEXT NOT NULL,
        device_id TEXT,
        severity  INTEGER,
        source    TEXT NOT NULL DEFAULT '',
        message   TEXT NOT NULL,
        body      TEXT
    );
    CREATE INDEX logs_stream_ts ON logs (stream, ts);
    CREATE INDEX logs_device_ts ON logs (device_id, ts);

    CREATE TABLE configs (
        id        INTEGER PRIMARY KEY AUTOINCREMENT,
        device_id TEXT NOT NULL,
        kind      TEXT NOT NULL,
        sha256    TEXT NOT NULL,
        content   BLOB NOT NULL,
        lines     INTEGER NOT NULL,
        taken_at  INTEGER NOT NULL,
        source    TEXT NOT NULL,
        note      TEXT NOT NULL DEFAULT ''
    );
    CREATE INDEX configs_device ON configs (device_id, kind, taken_at);
    ",
    // v2
    "
    -- `named` below is the uniqueness check every create and rename makes.
    -- Without this it reads and deserialises the whole collection, which made
    -- adding a device quadratic in the number of devices already there.
    CREATE INDEX docs_name ON docs (collection, lower(json_extract(body, '$.name')));
    ",
    // v3
    "
    -- Places (`nocturne-places`): buildings, racks, ports and cables. Tables
    -- of their own, because what must not happen twice is an index here and
    -- not a check in a program: one cable in a socket, one name under a
    -- place, one thing for a device, one number for a cable.
    CREATE TABLE places_record (
        kind TEXT NOT NULL,
        id   TEXT NOT NULL,
        rev  INTEGER NOT NULL,  -- the step that wrote it last
        slot TEXT UNIQUE,       -- what only one record may have, if anything
        body TEXT NOT NULL,
        PRIMARY KEY (kind, id)
    ) WITHOUT ROWID;

    CREATE TABLE places_end (
        socket TEXT PRIMARY KEY,
        cable  TEXT NOT NULL,
        line   INTEGER NOT NULL,
        side   TEXT NOT NULL    -- `a` or `b`
    ) WITHOUT ROWID;
    CREATE INDEX places_end_cable ON places_end (cable);

    -- The history. A line stays for ever; what the rows said before and after
    -- goes with the time, and then the step can no longer be taken back.
    CREATE TABLE places_step (
        id        INTEGER PRIMARY KEY AUTOINCREMENT,
        at        INTEGER NOT NULL,  -- of the work
        stored_at INTEGER NOT NULL,
        by_id     TEXT NOT NULL,
        by        TEXT NOT NULL,
        title     TEXT NOT NULL,
        how       TEXT NOT NULL,
        ticket    TEXT,
        run       TEXT,
        once      TEXT UNIQUE,
        ops_hash  TEXT NOT NULL,
        undoes    INTEGER,
        undone_by INTEGER,
        head      TEXT NOT NULL,     -- what it touched, by the names of then
        body      BLOB               -- every row before and after, compressed
    );
    CREATE INDEX places_step_stored ON places_step (stored_at);

    CREATE TABLE places_step_ref (
        ref    TEXT NOT NULL,
        step   INTEGER NOT NULL,
        inside INTEGER NOT NULL,  -- 1: it happened in that place
        PRIMARY KEY (ref, step)
    ) WITHOUT ROWID;
    CREATE INDEX places_step_ref_step ON places_step_ref (step);

    -- Given once and never again: a line stays when the record goes.
    CREATE TABLE places_code (
        side  TEXT NOT NULL,      -- a lab, or empty for the real network
        code  TEXT NOT NULL,
        ref   TEXT NOT NULL,
        until INTEGER,
        PRIMARY KEY (side, code)
    ) WITHOUT ROWID;
    CREATE TABLE places_number (
        side   TEXT NOT NULL,
        number TEXT NOT NULL,
        cable  TEXT NOT NULL,
        until  INTEGER,
        PRIMARY KEY (side, number)
    ) WITHOUT ROWID;

    -- Port tests, runs through a closet, and what each of them opened.
    CREATE TABLE places_run (
        id         TEXT PRIMARY KEY,
        kind       TEXT NOT NULL,
        place      TEXT,
        started_at INTEGER NOT NULL,
        ended_at   INTEGER,
        body       TEXT NOT NULL
    ) WITHOUT ROWID;

    -- What devices said, as far as it must outlive the reading. Nothing in
    -- these can become a record by itself.
    CREATE TABLE places_seen_device (
        device_id TEXT PRIMARY KEY,
        name      TEXT NOT NULL,
        model     TEXT,
        serial    TEXT,
        lab_id    TEXT,
        at        INTEGER NOT NULL,
        gone_at   INTEGER,
        body      TEXT NOT NULL    -- earlier names
    ) WITHOUT ROWID;
    CREATE TABLE places_seen_port (
        device_id TEXT NOT NULL,
        port      TEXT NOT NULL,
        body      TEXT NOT NULL,
        days      BLOB,            -- the days it was watched, a bit each
        PRIMARY KEY (device_id, port)
    ) WITHOUT ROWID;
    CREATE TABLE places_seen_story (
        key      TEXT PRIMARY KEY,
        first_at INTEGER NOT NULL,
        last_at  INTEGER NOT NULL,
        body     TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE TABLE places_seen_day (
        place     TEXT NOT NULL,
        day       INTEGER NOT NULL,
        compared  INTEGER NOT NULL,
        agreed    INTEGER NOT NULL,
        different INTEGER NOT NULL,
        unclear   INTEGER NOT NULL,
        PRIMARY KEY (place, day)
    ) WITHOUT ROWID;
    ",
];

/// Raw samples older than this are served from 5-minute roll-ups…
const RAW_RETENTION_MS: i64 = 48 * 3_600_000;
/// …and 5-minute roll-ups older than this from hourly ones.
const FINE_RETENTION_MS: i64 = 30 * 86_400_000;
const COARSE_RETENTION_MS: i64 = 400 * 86_400_000;
const FINE_RES_S: i64 = 300;
const COARSE_RES_S: i64 = 3_600;
const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 24 * HOUR_MS;

/// Under this key: the moment up to which samples have been rolled up.
const ROLLED_TO: &str = "samples.rolled_to";

/// Hourly values of the series `?3` to `?4`, from the 5-minute ones of `?1` up to `?2`.
const HOURS_FROM_FINE: &str = "
    INSERT INTO rollups (series_id, res, bucket, min, max, avg, count)
    SELECT series_id, 3600, (bucket / 3600000) * 3600000, MIN(min), MAX(max), SUM(avg * count) / SUM(count), SUM(count)
    FROM rollups WHERE series_id BETWEEN ?3 AND ?4 AND res = 300 AND bucket >= ?1 AND bucket < ?2
    GROUP BY series_id, bucket / 3600000";

/// A bucket worked out again replaces the stored one unless it knows less:
/// with some of its samples aged out, the stored value is the true one.
const KEEP_THE_FULLER: &str = "
    ON CONFLICT (series_id, res, bucket) DO UPDATE
    SET min = excluded.min, max = excluded.max, avg = excluded.avg, count = excluded.count
    WHERE excluded.count >= rollups.count";

/// The beginning of the bucket of `seconds` that `at` lies in.
fn floor_to(at: i64, seconds: i64) -> i64 {
    at.div_euclid(seconds * 1_000) * seconds * 1_000
}

pub struct Store {
    conn: Mutex<Connection>,
    series_cache: Mutex<HashMap<(String, String, String), i64>>,
}

/// One entry of the log stream.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEntry {
    #[serde(default)]
    pub id: i64,
    pub ts: i64,
    /// `syslog`, `trap`, `audit`, `event`, …
    pub stream: String,
    #[serde(default)]
    pub device_id: Option<String>,
    /// Syslog-style severity, 0 (emergency) … 7 (debug).
    #[serde(default)]
    pub severity: Option<u8>,
    #[serde(default)]
    pub source: String,
    pub message: String,
    /// Structured payload, stream-specific.
    #[serde(default)]
    pub body: Option<Value>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogQuery {
    pub stream: Option<String>,
    pub device_id: Option<String>,
    /// Keep entries at least this severe (numerically ≤).
    pub max_severity: Option<u8>,
    /// Case-insensitive substring of the message or source.
    pub text: Option<String>,
    pub since: Option<i64>,
    pub until: Option<i64>,
    /// Page backwards: only entries with a smaller id.
    pub before_id: Option<i64>,
    pub limit: Option<u32>,
}

/// A stored configuration snapshot (without its content).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfigVersion {
    pub id: i64,
    pub device_id: String,
    /// `running` or `startup`.
    pub kind: String,
    pub sha256: String,
    pub lines: u32,
    pub taken_at: i64,
    /// `manual`, `scheduled`, `pre-change`, `post-change`, `import`.
    pub source: String,
    pub note: String,
}

/// One point of a metric query: a bucket with min/avg/max (equal for raw samples).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub ts: i64,
    pub min: f64,
    pub avg: f64,
    pub max: f64,
}

impl Store {
    pub fn open(path: &Path) -> AppResult<Store> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // FULL syncs the log at every commit. Under NORMAL it is synced only
        // at checkpoints, and SQLite documents that a transaction committed
        // that way can roll back after a power cut or an OS crash: an
        // invoice number already handed to a customer would be handed out
        // again, an approval or an audit entry would be gone. The cost at
        // the monitor's write rate is measured in `docs/ARCHITECTURE.md`.
        conn.pragma_update(None, "synchronous", "FULL")?;
        Store::init(conn, Some(path))
    }

    pub fn in_memory() -> AppResult<Store> {
        Store::init(Connection::open_in_memory()?, None)
    }

    /// `path` is the database file, `None` for one in memory.
    fn init(conn: Connection, path: Option<&Path>) -> AppResult<Store> {
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version as usize > SCHEMA.len() {
            return Err(AppError::conflict(newer_data(version, path)));
        }
        let kept = match path {
            Some(path) if version > 0 && (version as usize) < SCHEMA.len() => {
                Some(keep_copy(&conn, path, version)?)
            }
            _ => None,
        };
        for (index, migration) in SCHEMA.iter().enumerate().skip(version as usize) {
            conn.execute_batch(&format!(
                "BEGIN;\n{migration}\nPRAGMA user_version = {};\nCOMMIT;",
                index + 1
            ))?;
        }
        // Only once the upgrade has gone through: one that failed half way
        // leaves every copy there was.
        if let (Some(path), Some(kept)) = (path, kept) {
            prune_copies(path, &kept);
        }
        Ok(Store {
            conn: Mutex::new(conn),
            series_cache: Mutex::new(HashMap::new()),
        })
    }

    /// Run a closure with the connection. Keep it short: every caller waits.
    pub fn with<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> AppResult<T> {
        Ok(work(&self.conn.lock())?)
    }

    /// Run a closure inside a transaction; an error rolls everything back.
    pub fn transaction<T>(
        &self,
        work: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    ) -> AppResult<T> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let value = work(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    /// Like [`transaction`](Self::transaction), for what the monitor writes
    /// again at its next poll — samples, the series they belong to, their
    /// roll-ups. The commit is not synced by itself (`synchronous=NORMAL`)
    /// but by the next commit that is, or the next checkpoint: a power cut
    /// can cost its last seconds, a gap in a chart and never a wrong value.
    /// Synced one by one, the series a device's first polls create — one
    /// per metric and interface, each its own commit — were 94% of the
    /// syncs a lab of 20 switches made in the minutes after it started
    /// (`docs/ARCHITECTURE.md`, Data).
    fn relaxed<T>(
        &self,
        work: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    ) -> AppResult<T> {
        let conn = self.conn.lock();
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let mut conn = SyncedAfter(conn);
        let tx = conn.0.transaction()?;
        let value = work(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    /// Like [`transaction`](Self::transaction), and what it replaces or
    /// deletes is overwritten in the file and not only given up: for texts
    /// that somebody may later ask to be gone. SQLite leaves them where they
    /// were until the room is needed. Not for everything, because every page
    /// that becomes free is written once more.
    pub fn scrubbed<T>(
        &self,
        work: impl FnOnce(&rusqlite::Transaction<'_>) -> rusqlite::Result<T>,
    ) -> AppResult<T> {
        let conn = self.conn.lock();
        conn.query_row("PRAGMA secure_delete = ON", [], |_| Ok(()))?;
        let mut conn = ScrubbedUntil(conn);
        let tx = conn.0.transaction()?;
        let value = work(&tx)?;
        tx.commit()?;
        Ok(value)
    }

    /// Bring everything from the write-ahead log into the file and empty the
    /// log, which has every page as it was at the last commits. `false` where
    /// another program is reading: then it goes with a later checkpoint.
    pub fn empty_log(&self) -> AppResult<bool> {
        self.with(|conn| {
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                row.get::<_, i64>(0)
            })
        })
        .map(|busy| busy == 0)
    }

    // ------------------------------------------------------------ documents

    /// Insert or replace a document.
    pub fn put<T: Serialize>(&self, collection: &str, id: &str, value: &T) -> AppResult<()> {
        let body = serde_json::to_string(value)?;
        let now = now_ms();
        self.with(|conn| {
            conn.execute(
                "INSERT INTO docs (collection, id, body, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)
                 ON CONFLICT (collection, id) DO UPDATE SET body = excluded.body, updated_at = excluded.updated_at",
                params![collection, id, body, now],
            )
        })?;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(&self, collection: &str, id: &str) -> AppResult<Option<T>> {
        let body: Option<String> = self.with(|conn| {
            conn.query_row(
                "SELECT body FROM docs WHERE collection = ?1 AND id = ?2",
                params![collection, id],
                |row| row.get(0),
            )
            .optional()
        })?;
        body.map(|body| decode(collection, id, &body)).transpose()
    }

    /// Like [`get`](Self::get), but a missing document is a `not_found` error naming `what`.
    pub fn require<T: DeserializeOwned>(
        &self,
        collection: &str,
        id: &str,
        what: &str,
    ) -> AppResult<T> {
        self.get(collection, id)?
            .ok_or_else(|| AppError::not_found(format!("{what} `{id}`")))
    }

    /// Every document of a collection, oldest first.
    pub fn list<T: DeserializeOwned>(&self, collection: &str) -> AppResult<Vec<T>> {
        let rows: Vec<(String, String)> = self.with(|conn| {
            let mut statement = conn.prepare_cached(
                "SELECT id, body FROM docs WHERE collection = ?1 ORDER BY created_at, id",
            )?;
            let rows =
                statement.query_map(params![collection], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect()
        })?;
        rows.iter()
            .map(|(id, body)| decode(collection, id, body))
            .collect()
    }

    pub fn delete(&self, collection: &str, id: &str) -> AppResult<bool> {
        let removed = self.with(|conn| {
            conn.execute(
                "DELETE FROM docs WHERE collection = ?1 AND id = ?2",
                params![collection, id],
            )
        })?;
        Ok(removed > 0)
    }

    pub fn count(&self, collection: &str) -> AppResult<u64> {
        let count: i64 = self.with(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM docs WHERE collection = ?1",
                params![collection],
                |row| row.get(0),
            )
        })?;
        Ok(count.max(0) as u64)
    }

    // ------------------------------------------------------------- settings

    /// The id of a document in `collection` whose `name` matches `name`,
    /// ignoring case — the uniqueness check that every create and rename
    /// makes, as a lookup rather than a scan.
    ///
    /// `lower()` here is SQLite's, which is ASCII-only, and so is
    /// `str::eq_ignore_ascii_case` that callers use on an already-loaded
    /// list: the two agree, and the index in schema v2 matches this
    /// expression exactly so that it is used.
    pub fn named(&self, collection: &str, name: &str) -> AppResult<Option<String>> {
        self.with(|conn| {
            conn.query_row(
                "SELECT id FROM docs
                  WHERE collection = ?1
                    AND lower(json_extract(body, '$.name')) = lower(?2)
                  LIMIT 1",
                params![collection, name],
                |row| row.get::<_, String>(0),
            )
            .optional()
        })
    }

    pub fn kv_get<T: DeserializeOwned>(&self, key: &str) -> AppResult<Option<T>> {
        let value: Option<String> = self.with(|conn| {
            conn.query_row("SELECT value FROM kv WHERE key = ?1", params![key], |row| {
                row.get(0)
            })
            .optional()
        })?;
        value.map(|value| decode("kv", key, &value)).transpose()
    }

    pub fn kv_set<T: Serialize>(&self, key: &str, value: &T) -> AppResult<()> {
        let value = serde_json::to_string(value)?;
        self.with(|conn| {
            conn.execute(
                "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
        })?;
        Ok(())
    }

    pub fn kv_delete(&self, key: &str) -> AppResult<()> {
        self.with(|conn| conn.execute("DELETE FROM kv WHERE key = ?1", params![key]))?;
        Ok(())
    }

    // -------------------------------------------------------------- secrets

    pub(crate) fn secret_put(&self, id: &str, nonce: &[u8], ciphertext: &[u8]) -> AppResult<()> {
        self.with(|conn| {
            conn.execute(
                "INSERT INTO secrets (id, nonce, ciphertext, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (id) DO UPDATE SET nonce = excluded.nonce, ciphertext = excluded.ciphertext, updated_at = excluded.updated_at",
                params![id, nonce, ciphertext, now_ms()],
            )
        })?;
        Ok(())
    }

    pub(crate) fn secret_get(&self, id: &str) -> AppResult<Option<(Vec<u8>, Vec<u8>)>> {
        self.with(|conn| {
            conn.query_row(
                "SELECT nonce, ciphertext FROM secrets WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
        })
    }

    pub(crate) fn secret_delete(&self, id: &str) -> AppResult<()> {
        self.with(|conn| conn.execute("DELETE FROM secrets WHERE id = ?1", params![id]))?;
        Ok(())
    }

    /// Ids of stored secrets that start with `prefix`.
    pub(crate) fn secret_ids(&self, prefix: &str) -> AppResult<Vec<String>> {
        self.with(|conn| {
            let mut statement = conn
                .prepare_cached("SELECT id FROM secrets WHERE id >= ?1 AND id < ?2 ORDER BY id")?;
            // The smallest string greater than every string with this prefix.
            let upper = format!("{prefix}\u{10FFFF}");
            let rows = statement.query_map(params![prefix, upper], |row| row.get(0))?;
            rows.collect()
        })
    }

    // ----------------------------------------------------------------- logs

    pub fn log_append(&self, entry: &LogEntry) -> AppResult<i64> {
        let body = entry.body.as_ref().map(serde_json::to_string).transpose()?;
        self.with(|conn| {
            conn.execute(
                "INSERT INTO logs (ts, stream, device_id, severity, source, message, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![entry.ts, entry.stream, entry.device_id, entry.severity, entry.source, entry.message, body],
            )?;
            Ok(conn.last_insert_rowid())
        })
    }

    /// Newest first.
    pub fn log_query(&self, query: &LogQuery) -> AppResult<Vec<LogEntry>> {
        let mut sql = String::from(
            "SELECT id, ts, stream, device_id, severity, source, message, body FROM logs WHERE 1=1",
        );
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        let mut bind = |sql: &mut String, clause: &str, value: rusqlite::types::Value| {
            sql.push_str(clause);
            args.push(value);
        };
        if let Some(stream) = &query.stream {
            bind(&mut sql, " AND stream = ?", stream.clone().into());
        }
        if let Some(device_id) = &query.device_id {
            bind(&mut sql, " AND device_id = ?", device_id.clone().into());
        }
        if let Some(severity) = query.max_severity {
            bind(&mut sql, " AND severity <= ?", i64::from(severity).into());
        }
        if let Some(since) = query.since {
            bind(&mut sql, " AND ts >= ?", since.into());
        }
        if let Some(until) = query.until {
            bind(&mut sql, " AND ts <= ?", until.into());
        }
        if let Some(before) = query.before_id {
            bind(&mut sql, " AND id < ?", before.into());
        }
        if let Some(text) = query.text.as_deref().filter(|text| !text.trim().is_empty()) {
            let pattern = format!(
                "%{}%",
                text.trim()
                    .replace('\\', "\\\\")
                    .replace('%', "\\%")
                    .replace('_', "\\_")
            );
            sql.push_str(" AND (message LIKE ? ESCAPE '\\' OR source LIKE ? ESCAPE '\\')");
            args.push(pattern.clone().into());
            args.push(pattern.into());
        }
        sql.push_str(" ORDER BY id DESC LIMIT ?");
        args.push(i64::from(query.limit.unwrap_or(200).clamp(1, 5000)).into());

        self.with(|conn| {
            let mut statement = conn.prepare(&sql)?;
            let rows = statement.query_map(rusqlite::params_from_iter(args.iter()), |row| {
                let body: Option<String> = row.get(7)?;
                Ok(LogEntry {
                    id: row.get(0)?,
                    ts: row.get(1)?,
                    stream: row.get(2)?,
                    device_id: row.get(3)?,
                    severity: row.get(4)?,
                    source: row.get(5)?,
                    message: row.get(6)?,
                    body: body.and_then(|body| serde_json::from_str(&body).ok()),
                })
            })?;
            rows.collect()
        })
    }

    /// Delete entries of `stream` older than `before`; returns how many.
    pub fn log_prune(&self, stream: &str, before: i64) -> AppResult<usize> {
        self.with(|conn| {
            conn.execute(
                "DELETE FROM logs WHERE stream = ?1 AND ts < ?2",
                params![stream, before],
            )
        })
    }

    // -------------------------------------------------------------- metrics

    /// The id of a series, creating it on first use.
    pub fn series_id(&self, device_id: &str, metric: &str, instance: &str) -> AppResult<i64> {
        let key = (
            device_id.to_string(),
            metric.to_string(),
            instance.to_string(),
        );
        if let Some(id) = self.series_cache.lock().get(&key) {
            return Ok(*id);
        }
        let id = self.relaxed(|tx| {
            tx.execute(
                "INSERT OR IGNORE INTO series (device_id, metric, instance) VALUES (?1, ?2, ?3)",
                params![device_id, metric, instance],
            )?;
            tx.query_row(
                "SELECT id FROM series WHERE device_id = ?1 AND metric = ?2 AND instance = ?3",
                params![device_id, metric, instance],
                |row| row.get(0),
            )
        })?;
        self.series_cache.lock().insert(key, id);
        Ok(id)
    }

    /// `(metric, instance)` pairs recorded for a device.
    pub fn series_of(&self, device_id: &str) -> AppResult<Vec<(String, String)>> {
        self.with(|conn| {
            let mut statement = conn.prepare_cached("SELECT metric, instance FROM series WHERE device_id = ?1 ORDER BY metric, instance")?;
            let rows = statement.query_map(params![device_id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect()
        })
    }

    /// Store a batch of `(series, timestamp, value)` samples in one transaction.
    pub fn samples_insert(&self, samples: &[(i64, i64, f64)]) -> AppResult<()> {
        if samples.is_empty() {
            return Ok(());
        }
        self.relaxed(|tx| {
            let mut statement = tx.prepare_cached(
                "INSERT OR REPLACE INTO samples (series_id, ts, value) VALUES (?1, ?2, ?3)",
            )?;
            for (series, ts, value) in samples {
                if value.is_finite() {
                    statement.execute(params![series, ts, value])?;
                }
            }
            Ok(())
        })
    }

    /// Points of one series between `since` and `until`, at the finest
    /// resolution that still exists for that range and yields at most
    /// `max_points` (raw samples are bucketed when there are more).
    pub fn samples_query(
        &self,
        series_id: i64,
        since: i64,
        until: i64,
        max_points: usize,
    ) -> AppResult<Vec<Point>> {
        let max_points = max_points.clamp(2, 5_000) as i64;
        let span = (until - since).max(1);
        let now = now_ms();
        let raw_available = since >= now - RAW_RETENTION_MS;
        let fine_available = since >= now - FINE_RETENTION_MS;
        // Bucket width needed to stay under max_points.
        let wanted_ms = (span / max_points).max(1);

        self.with(|conn| {
            let (sql, bucket_ms): (&str, i64) = if raw_available && wanted_ms < FINE_RES_S * 1000 {
                (
                    "SELECT (ts / ?4) * ?4 AS b, MIN(value), AVG(value), MAX(value) FROM samples
                     WHERE series_id = ?1 AND ts >= ?2 AND ts <= ?3 GROUP BY b ORDER BY b",
                    wanted_ms,
                )
            } else {
                let res = if fine_available && wanted_ms < COARSE_RES_S * 1000 { FINE_RES_S } else { COARSE_RES_S };
                let width = (wanted_ms / (res * 1000)).max(1) * res * 1000;
                (
                    if res == FINE_RES_S {
                        "SELECT (bucket / ?4) * ?4 AS b, MIN(min), SUM(avg * count) / SUM(count), MAX(max) FROM rollups
                         WHERE series_id = ?1 AND res = 300 AND bucket >= ?2 AND bucket <= ?3 GROUP BY b ORDER BY b"
                    } else {
                        "SELECT (bucket / ?4) * ?4 AS b, MIN(min), SUM(avg * count) / SUM(count), MAX(max) FROM rollups
                         WHERE series_id = ?1 AND res = 3600 AND bucket >= ?2 AND bucket <= ?3 GROUP BY b ORDER BY b"
                    },
                    width,
                )
            };
            let mut statement = conn.prepare_cached(sql)?;
            let rows = statement.query_map(params![series_id, since, until, bucket_ms], |row| {
                Ok(Point { ts: row.get(0)?, min: row.get(1)?, avg: row.get(2)?, max: row.get(3)? })
            })?;
            rows.collect()
        })
    }

    /// The most recent sample of a series.
    pub fn sample_latest(&self, series_id: i64) -> AppResult<Option<(i64, f64)>> {
        self.with(|conn| {
            conn.query_row(
                "SELECT ts, value FROM samples WHERE series_id = ?1 ORDER BY ts DESC LIMIT 1",
                params![series_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
        })
    }

    /// Fold raw samples into 5-minute and hourly roll-ups and drop what has
    /// aged out. Idempotent; meant to run every few minutes to an hour.
    ///
    /// Two things keep a stored bucket whole. Every range starts at the
    /// beginning of a bucket and every cut is made at the beginning of an
    /// hour, so no bucket is ever worked out from the part of itself that
    /// lies inside the range. And each pass starts where the last one ended,
    /// however long ago that was: what was measured in the last minutes
    /// before the application was closed for a weekend is rolled up on
    /// Monday, before the raw samples are dropped.
    ///
    /// `now` says what is rolled up, `deleting` what goes: the moment from
    /// which age is measured ([`crate::clock::for_deleting`]), or `None` to
    /// delete nothing in this pass.
    pub fn samples_maintain(&self, now: i64, deleting: Option<i64>) -> AppResult<()> {
        let rolled_to: Option<i64> = self.kv_get(ROLLED_TO)?;
        if rolled_to.is_none() {
            self.mend_hours(now)?;
        }
        // Recomputing what is recent costs nothing and takes in a sample
        // that was stored late.
        let fine_from = (now - 6 * HOUR_MS).min(rolled_to.unwrap_or(0));
        let coarse_from = (now - 3 * DAY_MS).min(rolled_to.unwrap_or(i64::MAX));
        self.relaxed(|tx| {
            tx.execute(
                &format!(
                    "INSERT INTO rollups (series_id, res, bucket, min, max, avg, count)
                     SELECT series_id, 300, (ts / 300000) * 300000, MIN(value), MAX(value), AVG(value), COUNT(*)
                     FROM samples WHERE ts >= ?1 AND ts < ?2 GROUP BY series_id, ts / 300000
                     {KEEP_THE_FULLER}"
                ),
                params![floor_to(fine_from, FINE_RES_S), floor_to(now, FINE_RES_S)],
            )?;
            tx.execute(
                &format!("{HOURS_FROM_FINE} {KEEP_THE_FULLER}"),
                params![
                    floor_to(coarse_from, COARSE_RES_S),
                    floor_to(now, COARSE_RES_S),
                    i64::MIN,
                    i64::MAX
                ],
            )?;
            if let Some(deleting) = deleting {
                // The two finer ones live on in the roll-up above them, so
                // they are let go without the margin that `deleting` has.
                let cut = |from: i64, keep: i64| floor_to(from - keep, COARSE_RES_S);
                let sure = (deleting + SLACK_MS).min(now);
                tx.execute("DELETE FROM samples WHERE ts < ?1", params![cut(sure, RAW_RETENTION_MS)])?;
                tx.execute("DELETE FROM rollups WHERE res = 300 AND bucket < ?1", params![cut(sure, FINE_RETENTION_MS)])?;
                tx.execute("DELETE FROM rollups WHERE res = 3600 AND bucket < ?1", params![cut(deleting, COARSE_RETENTION_MS)])?;
            }
            tx.execute(
                "INSERT INTO kv (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![ROLLED_TO, now.to_string()],
            )?;
            Ok(())
        })
    }

    /// Work every hourly value out again from the 5-minute ones that are
    /// still there. Up to this version each hour was replaced, once it was
    /// three days old, by what its last part alone said; the 5-minute values
    /// were never touched, so 30 days of hours can be put right.
    ///
    /// Done once, by the first pass that finds no [`ROLLED_TO`]. A month of
    /// every series is too much to hold the store for, so it goes a few
    /// series at a time and everybody else gets in between; cut off half way
    /// it starts over at the next pass, which changes nothing twice.
    fn mend_hours(&self, now: i64) -> AppResult<()> {
        let series: Vec<i64> = self.with(|conn| {
            let mut statement = conn.prepare("SELECT id FROM series ORDER BY id")?;
            let rows = statement.query_map([], |row| row.get(0))?;
            rows.collect()
        })?;
        for few in series.chunks(50) {
            let (Some(first), Some(last)) = (few.first(), few.last()) else {
                continue;
            };
            self.relaxed(|tx| {
                tx.execute(
                    &format!("{HOURS_FROM_FINE} {KEEP_THE_FULLER}"),
                    params![0, floor_to(now, COARSE_RES_S), first, last],
                )
            })?;
        }
        Ok(())
    }

    /// Remove every series, sample and roll-up of a device.
    pub fn samples_forget_device(&self, device_id: &str) -> AppResult<()> {
        self.transaction(|tx| {
            tx.execute("DELETE FROM samples WHERE series_id IN (SELECT id FROM series WHERE device_id = ?1)", params![device_id])?;
            tx.execute("DELETE FROM rollups WHERE series_id IN (SELECT id FROM series WHERE device_id = ?1)", params![device_id])?;
            tx.execute("DELETE FROM series WHERE device_id = ?1", params![device_id])?;
            Ok(())
        })?;
        self.series_cache
            .lock()
            .retain(|(device, _, _), _| device != device_id);
        Ok(())
    }

    // -------------------------------------------------------------- configs

    /// Store a configuration snapshot. If the content is identical to the
    /// device's latest snapshot of that kind, nothing new is stored and the
    /// existing version is returned with `false`.
    pub fn config_insert(
        &self,
        device_id: &str,
        kind: &str,
        content: &str,
        source: &str,
        note: &str,
    ) -> AppResult<(ConfigVersion, bool)> {
        let sha256 = hex::encode(Sha256::digest(content.as_bytes()));
        if let Some(latest) = self.config_latest(device_id, kind)?
            && latest.sha256 == sha256
        {
            return Ok((latest, false));
        }
        let mut encoder =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(content.as_bytes())?;
        let compressed = encoder.finish()?;
        let lines = content.lines().count() as u32;
        let taken_at = now_ms();
        let id = self.with(|conn| {
            conn.execute(
                "INSERT INTO configs (device_id, kind, sha256, content, lines, taken_at, source, note) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![device_id, kind, sha256, compressed, lines, taken_at, source, note],
            )?;
            Ok(conn.last_insert_rowid())
        })?;
        let version = ConfigVersion {
            id,
            device_id: device_id.to_string(),
            kind: kind.to_string(),
            sha256,
            lines,
            taken_at,
            source: source.to_string(),
            note: note.to_string(),
        };
        Ok((version, true))
    }

    /// Snapshots of a device, newest first. `kind` of `None` lists every kind.
    ///
    /// Newest by number, here and wherever versions are put in order: numbers
    /// are given out in the order the snapshots were taken, whatever day the
    /// computer's clock put on them. By their date, one taken while the clock
    /// was nine years ahead would be the latest for nine years, each backup
    /// after it a change, and the real history the first to be let go.
    pub fn config_versions(
        &self,
        device_id: &str,
        kind: Option<&str>,
    ) -> AppResult<Vec<ConfigVersion>> {
        self.with(|conn| {
            let mut statement = conn.prepare_cached(
                "SELECT id, device_id, kind, sha256, lines, taken_at, source, note FROM configs
                 WHERE device_id = ?1 AND (?2 IS NULL OR kind = ?2) ORDER BY id DESC",
            )?;
            let rows = statement.query_map(params![device_id, kind], version_from_row)?;
            rows.collect()
        })
    }

    pub fn config_latest(&self, device_id: &str, kind: &str) -> AppResult<Option<ConfigVersion>> {
        self.with(|conn| {
            conn.query_row(
                "SELECT id, device_id, kind, sha256, lines, taken_at, source, note FROM configs
                 WHERE device_id = ?1 AND kind = ?2 ORDER BY id DESC LIMIT 1",
                params![device_id, kind],
                version_from_row,
            )
            .optional()
        })
    }

    /// A snapshot and its text.
    pub fn config_get(&self, id: i64) -> AppResult<(ConfigVersion, String)> {
        let found: Option<(ConfigVersion, Vec<u8>)> = self.with(|conn| {
            conn.query_row(
                "SELECT id, device_id, kind, sha256, lines, taken_at, source, note, content FROM configs WHERE id = ?1",
                params![id],
                |row| Ok((version_from_row(row)?, row.get(8)?)),
            )
            .optional()
        })?;
        let (version, compressed) =
            found.ok_or_else(|| AppError::not_found(format!("configuration snapshot {id}")))?;
        let mut text = String::new();
        flate2::read::ZlibDecoder::new(compressed.as_slice())
            .read_to_string(&mut text)
            .map_err(|err| {
                AppError::internal(format!("configuration snapshot {id} is corrupt: {err}"))
            })?;
        Ok((version, text))
    }

    pub fn config_delete_device(&self, device_id: &str) -> AppResult<()> {
        self.with(|conn| {
            conn.execute(
                "DELETE FROM configs WHERE device_id = ?1",
                params![device_id],
            )
        })?;
        Ok(())
    }
}

/// Where the data as schema `version` left it is kept: beside the database,
/// named after the schema it holds.
fn copy_path(path: &Path, version: i64) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".schema-{version}"));
    path.with_file_name(name)
}

/// Where a copy is written before it is whole.
fn partial_path(copy: &Path) -> PathBuf {
    let mut partial = copy.as_os_str().to_owned();
    partial.push(".partial");
    PathBuf::from(partial)
}

/// The folder that holds the database.
fn folder_of(path: &Path) -> &Path {
    match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}

/// How large a copy of the database can be: the file and its log.
fn database_size(path: &Path) -> u64 {
    let mut log = path.as_os_str().to_owned();
    log.push("-wal");
    [path, Path::new(&log)]
        .iter()
        .filter_map(|file| std::fs::metadata(file).ok())
        .map(|metadata| metadata.len())
        .sum()
}

/// `52 KB`, `3.2 GB`: a size as a file manager shows it, rounded up, since
/// it says how much room to make.
fn readable_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1_000 {
        return format!("{bytes} bytes");
    }
    let mut size = bytes as f64 / 1_000.0;
    let mut unit = 0;
    // Above 999 a unit would round up to "1000": say it in the next one.
    while size > 999.0 && unit + 1 < UNITS.len() {
        size /= 1_000.0;
        unit += 1;
    }
    if size < 10.0 {
        format!("{:.1} {}", (size * 10.0).ceil() / 10.0, UNITS[unit])
    } else {
        format!("{:.0} {}", size.ceil(), UNITS[unit])
    }
}

/// Make the names just made in the database's folder survive a power cut,
/// not only the data they name. Windows cannot sync a folder without
/// `unsafe`; NTFS journals the rename.
#[cfg(unix)]
fn sync_folder(path: &Path) -> std::io::Result<()> {
    std::fs::File::open(folder_of(path))?.sync_all()
}

#[cfg(not(unix))]
fn sync_folder(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Copy the data, as it is, beside the database before a migration
/// upgrades it, and say where it is.
///
/// Both editions open the same data folder but are installed and updated
/// apart, and once one of them has upgraded the data the other refuses it
/// until it is upgraded too ([`newer_data`]). The copy is the way back. It
/// is a snapshot taken through SQLite, because the last commits may still
/// be in the write-ahead log where a copy of the file alone would miss
/// them. It is written under another name, synced, renamed, and the rename
/// synced before anything is upgraded: an interrupted copy is never
/// mistaken for a whole one, and a power cut cannot leave upgraded data
/// whose copy was never on the disk. Without a copy there is no upgrade:
/// the migration would take the way back with it. Only the newest copy is
/// kept ([`prune_copies`]).
fn keep_copy(conn: &Connection, path: &Path, version: i64) -> AppResult<PathBuf> {
    let copy = copy_path(path, version);
    let partial = partial_path(&copy);
    let folder = folder_of(path);
    let Some(target) = partial.to_str() else {
        return Err(AppError::internal(format!(
            "this version of Nocturne upgrades the data in {} and first keeps a copy of it as it was, which SQLite can only write into a folder whose path is valid Unicode. This one's is not, so nothing was upgraded or changed: move the data folder to a path that is, and start Nocturne on it with --data-dir or NOCTURNE_DATA_DIR",
            folder.display()
        )));
    };
    let failed = |reason: String| {
        AppError::internal(format!(
            "this version of Nocturne upgrades the data in {folder} (schema {version} to {to}) and first keeps a copy of it as it was, {copy}. The copy could not be made ({reason}), so nothing was upgraded or changed. It needs up to {size} free on the disk that holds {folder}: make room there and start Nocturne again",
            folder = folder.display(),
            to = SCHEMA.len(),
            copy = copy.display(),
            size = readable_size(database_size(path)),
        ))
    };
    match std::fs::remove_file(&partial) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(failed(err.to_string())),
    }
    tracing::info!(
        copy = %copy.display(),
        from = version,
        to = SCHEMA.len(),
        "keeping a copy of the data before upgrading it"
    );
    let copied = conn
        .execute("VACUUM INTO ?1", params![target])
        .map_err(|err| err.to_string())
        .and_then(|_| {
            // Through a handle that may write: Windows flushes a file only
            // for one (FlushFileBuffers needs write access) and refuses a
            // read-only handle with "Access is denied".
            std::fs::OpenOptions::new()
                .write(true)
                .open(&partial)
                .and_then(|file| file.sync_all())
                .and_then(|()| std::fs::rename(&partial, &copy))
                .map_err(|err| err.to_string())
        });
    if let Err(reason) = copied {
        let _ = std::fs::remove_file(&partial);
        return Err(failed(reason));
    }
    // The copy is in place and whole by now; a folder that refuses to be
    // synced (some network file systems do) must not stop every start.
    if let Err(err) = sync_folder(path) {
        tracing::warn!(%err, folder = %folder.display(), "the data folder could not be synced after the copy was put in place");
    }
    Ok(copy)
}

/// Delete the copies earlier upgrades made, and whatever an interrupted copy
/// left, once an upgrade has gone through with a copy of its own (`kept`).
///
/// Each is as large as the database was, so kept they would pile up, one
/// per upgrade. The newest is the one worth keeping: the data as it was just
/// before the latest upgrade, which the build that wrote it can still open.
/// A file is only taken for a copy when its whole name says so —
/// `nocturne.db.schema-<n>`, or that with `.partial` while it was written.
fn prune_copies(path: &Path, kept: &Path) {
    let (Some(name), Some(kept)) = (path.file_name(), kept.file_name()) else {
        return;
    };
    let prefix = format!("{}.schema-", name.to_string_lossy());
    let entries = match std::fs::read_dir(folder_of(path)) {
        Ok(entries) => entries,
        Err(err) => {
            tracing::warn!(%err, "the data folder could not be read for older copies of the data");
            return;
        }
    };
    for entry in entries.flatten() {
        let file = entry.file_name();
        let is_copy = file
            .to_str()
            .and_then(|file| file.strip_prefix(&prefix))
            .map(|rest| rest.strip_suffix(".partial").unwrap_or(rest))
            .is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            });
        if file == kept || !is_copy {
            continue;
        }
        let older = entry.path();
        match std::fs::remove_file(&older) {
            Ok(()) => tracing::info!(copy = %older.display(), "deleted an older copy of the data"),
            Err(err) => {
                tracing::warn!(%err, copy = %older.display(), "an older copy of the data could not be deleted")
            }
        }
    }
}

/// Why data a newer build wrote is refused, and where the copy that build
/// made for this one is, when there is one.
fn newer_data(version: i64, path: Option<&Path>) -> String {
    let mut message = format!(
        "this data was written by a newer version of Nocturne (schema {version}); upgrade the application"
    );
    let copy = path
        .map(|path| copy_path(path, SCHEMA.len() as i64))
        .filter(|copy| copy.is_file());
    if let Some(copy) = copy {
        message.push_str(&format!(
            ". The data as it was before that version upgraded it is kept in {}: to go back to it with this version, copy it into an empty folder as `nocturne.db`, together with `vault.key`, and start Nocturne on that folder (`--data-dir` or NOCTURNE_DATA_DIR). What was done since the upgrade is not in it",
            copy.display()
        ));
    }
    message
}

/// The connection, set back to syncing every commit when this is dropped,
/// however the work it was lent for ended: left at NORMAL, every later
/// commit would silently be one a power cut can undo.
struct SyncedAfter<'a>(parking_lot::MutexGuard<'a, Connection>);

impl Drop for SyncedAfter<'_> {
    fn drop(&mut self) {
        if let Err(err) = self.0.pragma_update(None, "synchronous", "FULL") {
            tracing::error!(%err, "the database could not be set back to syncing every commit");
        }
    }
}

/// The connection, set back to giving up what it deletes as it is.
struct ScrubbedUntil<'a>(parking_lot::MutexGuard<'a, Connection>);

impl Drop for ScrubbedUntil<'_> {
    fn drop(&mut self) {
        let off = self
            .0
            .query_row("PRAGMA secure_delete = OFF", [], |_| Ok(()));
        if let Err(err) = off {
            tracing::warn!(%err, "the database goes on overwriting what it deletes");
        }
    }
}

fn version_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ConfigVersion> {
    Ok(ConfigVersion {
        id: row.get(0)?,
        device_id: row.get(1)?,
        kind: row.get(2)?,
        sha256: row.get(3)?,
        lines: row.get(4)?,
        taken_at: row.get(5)?,
        source: row.get(6)?,
        note: row.get(7)?,
    })
}

fn decode<T: DeserializeOwned>(collection: &str, id: &str, body: &str) -> AppResult<T> {
    serde_json::from_str(body).map_err(|err| {
        AppError::internal(format!(
            "stored record {collection}/{id} cannot be read: {err}"
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Thing {
        name: String,
        #[serde(default)]
        added_later: u32,
    }

    #[test]
    fn a_name_is_found_by_index_whatever_its_case() {
        let store = Store::in_memory().unwrap();
        #[derive(Serialize)]
        struct Named {
            name: &'static str,
        }
        store
            .put("devices", "a", &Named { name: "CORE-SW1" })
            .unwrap();
        store
            .put("devices", "b", &Named { name: "acc-sw-2" })
            .unwrap();
        store
            .put("other", "c", &Named { name: "CORE-SW1" })
            .unwrap();

        assert_eq!(
            store.named("devices", "CORE-SW1").unwrap().as_deref(),
            Some("a")
        );
        // The point of it: a rename only has to ask, not read everything.
        assert_eq!(
            store.named("devices", "core-sw1").unwrap().as_deref(),
            Some("a")
        );
        assert_eq!(
            store.named("devices", "Acc-SW-2").unwrap().as_deref(),
            Some("b")
        );
        // A collection is its own namespace, and an absent name is absent.
        assert_eq!(store.named("other", "acc-sw-2").unwrap(), None);
        assert_eq!(store.named("devices", "nothing").unwrap(), None);

        // A document with no name at all does not match an empty name.
        #[derive(Serialize)]
        struct Nameless {
            note: &'static str,
        }
        store
            .put(
                "devices",
                "d",
                &Nameless {
                    note: "no name here",
                },
            )
            .unwrap();
        assert_eq!(store.named("devices", "").unwrap(), None);

        // And the index is really used, rather than the planner reading the table.
        let plan: String = store
            .with(|conn| {
                conn.query_row(
                    "EXPLAIN QUERY PLAN SELECT id FROM docs
                      WHERE collection = ?1
                        AND lower(json_extract(body, '$.name')) = lower(?2)",
                    params!["devices", "x"],
                    |row| row.get(3),
                )
            })
            .unwrap();
        assert!(plan.contains("docs_name"), "{plan}");
    }

    #[test]
    fn documents_round_trip_and_tolerate_schema_growth() {
        let store = Store::in_memory().unwrap();
        store.put("things", "a", &json!({"name": "first"})).unwrap();
        store
            .put(
                "things",
                "b",
                &Thing {
                    name: "second".into(),
                    added_later: 7,
                },
            )
            .unwrap();
        assert_eq!(
            store.get::<Thing>("things", "a").unwrap(),
            Some(Thing {
                name: "first".into(),
                added_later: 0
            })
        );
        assert_eq!(store.list::<Thing>("things").unwrap().len(), 2);
        assert_eq!(store.count("things").unwrap(), 2);
        store
            .put(
                "things",
                "a",
                &Thing {
                    name: "renamed".into(),
                    added_later: 1,
                },
            )
            .unwrap();
        assert_eq!(
            store.require::<Thing>("things", "a", "thing").unwrap().name,
            "renamed"
        );
        assert!(store.delete("things", "a").unwrap());
        assert!(!store.delete("things", "a").unwrap());
        assert_eq!(
            store
                .require::<Thing>("things", "a", "thing")
                .unwrap_err()
                .code,
            "not_found"
        );
        assert!(
            store.get::<Thing>("other", "b").unwrap().is_none(),
            "collections are separate"
        );
    }

    #[test]
    fn settings_and_reopen_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/nocturne.db");
        {
            let store = Store::open(&path).unwrap();
            store.kv_set("theme", &"night").unwrap();
            store
                .put(
                    "things",
                    "x",
                    &Thing {
                        name: "kept".into(),
                        added_later: 0,
                    },
                )
                .unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(
            store.kv_get::<String>("theme").unwrap().as_deref(),
            Some("night")
        );
        assert_eq!(store.count("things").unwrap(), 1);
        store.kv_delete("theme").unwrap();
        assert_eq!(store.kv_get::<String>("theme").unwrap(), None);
    }

    fn schema_of(path: &Path) -> i64 {
        Connection::open(path)
            .unwrap()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap()
    }

    fn copies_beside(path: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
            .filter(|name| name.starts_with("nocturne.db.schema-"))
            .collect();
        names.sort();
        names
    }

    /// Data as a build that knew only the first migration left it.
    fn earlier_schema(path: &Path) {
        Connection::open(path)
            .unwrap()
            .execute_batch(&format!(
                "BEGIN;\n{}\nPRAGMA user_version = 1;\nCOMMIT;",
                SCHEMA[0]
            ))
            .unwrap();
    }

    #[test]
    fn an_upgrade_keeps_the_copy_it_made_and_deletes_the_older_ones() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        earlier_schema(&path);
        // What earlier upgrades left, each as large as the database was: a
        // copy, and the start of one that was cut off. No build ever left a
        // copy with this number; it stands for any earlier one.
        for name in ["nocturne.db.schema-0", "nocturne.db.schema-0.partial"] {
            std::fs::write(dir.path().join(name), b"an older copy").unwrap();
        }
        // Not a copy, whatever it is called.
        std::fs::write(dir.path().join("nocturne.db.schema-notes"), b"mine").unwrap();

        drop(Store::open(&path).unwrap());

        assert_eq!(schema_of(&path), SCHEMA.len() as i64);
        assert_eq!(
            copies_beside(&path),
            ["nocturne.db.schema-1", "nocturne.db.schema-notes"],
            "one copy at a time, however many upgrades there were"
        );
        assert_eq!(schema_of(&dir.path().join("nocturne.db.schema-1")), 1);
    }

    #[test]
    fn the_room_a_copy_needs_is_said_as_a_file_manager_would_and_never_less() {
        assert_eq!(readable_size(999), "999 bytes");
        assert_eq!(readable_size(1_000), "1.0 KB");
        assert_eq!(readable_size(41_001), "42 KB");
        assert_eq!(readable_size(999_500), "1.0 MB");
        assert_eq!(readable_size(3_210_000_000), "3.3 GB");
        assert_eq!(readable_size(12_000_000_000_000), "12 TB");
    }

    #[test]
    fn a_copy_that_cannot_be_made_upgrades_nothing_and_says_what_to_do() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        earlier_schema(&path);
        // In the way of the copy's name, so the copy is written in full and
        // then cannot be put in place: the last step a full disk can fail.
        let obstacle = dir.path().join("nocturne.db.schema-1");
        std::fs::create_dir(&obstacle).unwrap();
        std::fs::write(obstacle.join("inside"), b"untouched").unwrap();

        let refused = Store::open(&path).err().expect("no copy, no upgrade");
        assert_eq!(refused.code, "internal");
        // Why, and what to do, in the sentence the server prints and the
        // desktop shows in its "cannot start" dialog.
        for said in [
            obstacle.display().to_string(),
            "could not be made".to_string(),
            "nothing was upgraded or changed".to_string(),
            format!("free on the disk that holds {}", dir.path().display()),
            "start Nocturne again".to_string(),
        ] {
            assert!(
                refused.message.contains(&said),
                "`{said}` in: {}",
                refused.message
            );
        }
        assert_eq!(schema_of(&path), 1, "not upgraded");
        assert_eq!(
            copies_beside(&path),
            ["nocturne.db.schema-1"],
            "nothing left that could pass for a copy: only what was in the way"
        );
        assert_eq!(
            std::fs::read(obstacle.join("inside")).unwrap(),
            b"untouched"
        );

        // Once the way is clear the same start goes through.
        std::fs::remove_dir_all(&obstacle).unwrap();
        drop(Store::open(&path).unwrap());
        assert_eq!(schema_of(&path), SCHEMA.len() as i64);
        assert_eq!(schema_of(&obstacle), 1);
    }

    #[test]
    fn a_commit_reaches_the_disk_before_it_returns() {
        // What a power cut can undo is not observable from a test, so the
        // setting that decides it is: with WAL and `synchronous=NORMAL` a
        // committed transaction can roll back after a power cut or an OS
        // crash, and a number handed out in it be handed out again.
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("nocturne.db")).unwrap();
        let (journal, synchronous): (String, i64) = store
            .with(|conn| {
                Ok((
                    conn.query_row("PRAGMA journal_mode", [], |row| row.get(0))?,
                    conn.query_row("PRAGMA synchronous", [], |row| row.get(0))?,
                ))
            })
            .unwrap();
        assert_eq!(journal, "wal");
        assert_eq!(synchronous, 2, "FULL: the log is synced at every commit");
    }

    #[test]
    fn what_is_scrubbed_is_in_no_file_any_more() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        let store = Store::open(&path).unwrap();
        // In a page with others, and in pages of its own.
        let (short, long) = ("WORDS-IN-A-ROW", "WORDS-OVER-PAGES ".repeat(2_000));
        let write = |text: &str| {
            store.scrubbed(|tx| {
                tx.execute(
                    "INSERT INTO kv (key, value) VALUES ('k', ?1)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                    params![text],
                )
            })
        };
        let in_files = |text: &str| {
            let log = dir.path().join("nocturne.db-wal");
            [&path, &log].into_iter().any(|file| {
                let bytes = std::fs::read(file).unwrap_or_default();
                bytes
                    .windows(text.len())
                    .any(|part| part == text.as_bytes())
            })
        };
        for text in [short, long.as_str(), "other"] {
            write(text).unwrap();
        }
        assert!(in_files(short), "the log has every page as it was");
        assert!(store.empty_log().unwrap());
        assert!(!in_files(short) && !in_files("WORDS-OVER-PAGES"));
        assert!(in_files("other"));

        // And everybody else's work is as quick as before, however it ended.
        let scrubs = || -> i64 {
            store
                .with(|conn| conn.query_row("PRAGMA secure_delete", [], |row| row.get(0)))
                .unwrap()
        };
        assert_eq!(scrubs(), 0);
        let refused = store.scrubbed(|tx| tx.execute("no SQL", []));
        assert!(refused.is_err());
        assert_eq!(scrubs(), 0);
    }

    #[test]
    fn what_the_monitor_writes_again_leaves_every_other_commit_synced() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("nocturne.db")).unwrap();
        let synchronous = |store: &Store| -> i64 {
            store
                .with(|conn| conn.query_row("PRAGMA synchronous", [], |row| row.get(0)))
                .unwrap()
        };

        let series = store.series_id("dev1", "if.in_bps", "Gi0/1").unwrap();
        store.samples_insert(&[(series, now_ms(), 1.0)]).unwrap();
        store
            .samples_maintain(now_ms(), Some(now_ms() - SLACK_MS))
            .unwrap();
        assert_eq!(store.sample_latest(series).unwrap().unwrap().1, 1.0);
        assert_eq!(synchronous(&store), 2, "back to FULL after the telemetry");

        // However the work in between ends.
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = store.relaxed(|_| -> rusqlite::Result<()> { panic!("a fault mid-write") });
        }));
        assert!(panicked.is_err());
        assert_eq!(synchronous(&store), 2, "back to FULL after a panic");
        assert!(
            store
                .relaxed(|_| Err::<(), _>(rusqlite::Error::InvalidQuery))
                .is_err()
        );
        assert_eq!(synchronous(&store), 2, "back to FULL after an error");
    }

    #[test]
    fn data_of_an_earlier_schema_is_copied_beside_itself_before_it_is_upgraded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        // What a build that knew only the first migration left behind, with
        // its last write still in the log: a copy of the file alone would
        // not have it.
        let earlier = Connection::open(&path).unwrap();
        earlier.pragma_update(None, "journal_mode", "WAL").unwrap();
        earlier
            .pragma_update(None, "wal_autocheckpoint", 0)
            .unwrap();
        earlier
            .execute_batch(&format!(
                "BEGIN;\n{}\nPRAGMA user_version = 1;\nCOMMIT;",
                SCHEMA[0]
            ))
            .unwrap();
        earlier
            .execute(
                "INSERT INTO kv (key, value) VALUES ('kept', '\"as it was\"')",
                [],
            )
            .unwrap();

        let store = Store::open(&path).unwrap();
        drop(earlier);
        store.kv_set("kept", &"after the upgrade").unwrap();
        drop(store);

        assert_eq!(schema_of(&path), SCHEMA.len() as i64);
        assert_eq!(copies_beside(&path), ["nocturne.db.schema-1"]);
        // The copy is the data as the earlier build knew it, and that build
        // opens it: its schema, its last write, nothing written since.
        let copy = dir.path().join("nocturne.db.schema-1");
        assert_eq!(schema_of(&copy), 1);
        let kept: String = Connection::open(&copy)
            .unwrap()
            .query_row("SELECT value FROM kv WHERE key = 'kept'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(kept, "\"as it was\"");

        // Data that is already current has nothing to keep a copy of.
        drop(Store::open(&path).unwrap());
        assert_eq!(copies_beside(&path), ["nocturne.db.schema-1"]);
        let fresh = tempfile::tempdir().unwrap();
        drop(Store::open(&fresh.path().join("nocturne.db")).unwrap());
        assert_eq!(
            copies_beside(&fresh.path().join("nocturne.db")),
            Vec::<String>::new()
        );
    }

    #[test]
    fn data_of_a_newer_schema_is_refused_and_the_copy_this_build_can_open_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nocturne.db");
        drop(Store::open(&path).unwrap());
        let newer = SCHEMA.len() + 1;
        Connection::open(&path)
            .unwrap()
            .pragma_update(None, "user_version", newer as i64)
            .unwrap();
        let refused = Store::open(&path).err().expect("newer data is refused");
        assert_eq!(refused.code, "conflict");
        assert!(
            refused.message.contains(&format!("schema {newer}")),
            "{}",
            refused.message
        );
        assert!(!refused.message.contains("copy"), "{}", refused.message);

        // The newer build kept the data as it was for this one.
        std::fs::write(
            dir.path()
                .join(format!("nocturne.db.schema-{}", SCHEMA.len())),
            b"",
        )
        .unwrap();
        let refused = Store::open(&path).err().expect("newer data is refused");
        assert!(
            refused
                .message
                .contains(&format!("nocturne.db.schema-{}", SCHEMA.len())),
            "{}",
            refused.message
        );
        assert!(refused.message.contains("vault.key"), "{}", refused.message);
        assert_eq!(schema_of(&path), newer as i64, "refused, so not touched");
    }

    #[test]
    fn logs_filter_and_page() {
        let store = Store::in_memory().unwrap();
        for (index, (stream, severity, message)) in [
            (
                "syslog",
                3,
                "%LINK-3-UPDOWN: Interface Gi0/1, changed state to down",
            ),
            ("syslog", 6, "Configured from console"),
            ("audit", 5, "device created"),
        ]
        .into_iter()
        .enumerate()
        {
            store
                .log_append(&LogEntry {
                    id: 0,
                    ts: 1_000 + index as i64,
                    stream: stream.into(),
                    device_id: Some("dev1".into()),
                    severity: Some(severity),
                    source: "10.0.0.1".into(),
                    message: message.into(),
                    body: Some(json!({"n": index})),
                })
                .unwrap();
        }
        let all = store.log_query(&LogQuery::default()).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].message, "device created", "newest first");
        assert_eq!(all[0].body, Some(json!({"n": 2})));

        let syslog = LogQuery {
            stream: Some("syslog".into()),
            ..LogQuery::default()
        };
        assert_eq!(store.log_query(&syslog).unwrap().len(), 2);
        let severe = LogQuery {
            max_severity: Some(3),
            ..LogQuery::default()
        };
        assert_eq!(store.log_query(&severe).unwrap().len(), 1);
        let text = LogQuery {
            text: Some("updown".into()),
            ..LogQuery::default()
        };
        assert_eq!(store.log_query(&text).unwrap().len(), 1);
        let literal_percent = LogQuery {
            text: Some("%".into()),
            ..LogQuery::default()
        };
        assert_eq!(
            store.log_query(&literal_percent).unwrap().len(),
            1,
            "% is matched literally"
        );
        let page = LogQuery {
            before_id: Some(all[0].id),
            limit: Some(1),
            ..LogQuery::default()
        };
        assert_eq!(
            store.log_query(&page).unwrap()[0].message,
            "Configured from console"
        );
        assert_eq!(store.log_prune("syslog", 1_001).unwrap(), 1);
    }

    #[test]
    fn samples_are_bucketed_rolled_up_and_pruned() {
        let store = Store::in_memory().unwrap();
        let series = store.series_id("dev1", "if.in_bps", "Gi0/1").unwrap();
        assert_eq!(
            store.series_id("dev1", "if.in_bps", "Gi0/1").unwrap(),
            series
        );
        assert_ne!(
            store.series_id("dev1", "if.in_bps", "Gi0/2").unwrap(),
            series
        );

        let now = now_ms();
        let start = now - 3_600_000;
        let samples: Vec<(i64, i64, f64)> = (0..360)
            .map(|i| (series, start + i * 10_000, (i % 60) as f64))
            .collect();
        store.samples_insert(&samples).unwrap();
        store.samples_insert(&[(series, now, f64::NAN)]).unwrap();

        let raw = store.samples_query(series, start, now, 1_000).unwrap();
        assert_eq!(raw.len(), 360);
        let coarse = store.samples_query(series, start, now, 36).unwrap();
        assert!(coarse.len() <= 37 && coarse.len() >= 30, "{}", coarse.len());
        assert!(
            coarse
                .iter()
                .all(|point| point.min <= point.avg && point.avg <= point.max)
        );
        assert_eq!(store.sample_latest(series).unwrap().unwrap().1, 59.0);

        store.samples_maintain(now, Some(now - SLACK_MS)).unwrap();
        let rollups: i64 = store
            .with(|conn| {
                conn.query_row("SELECT COUNT(*) FROM rollups WHERE res = 300", [], |row| {
                    row.get(0)
                })
            })
            .unwrap();
        assert!((11..=13).contains(&rollups), "{rollups}");

        // Far in the future everything raw has aged out, roll-ups answer instead.
        let later = now + RAW_RETENTION_MS + 3_600_000;
        store
            .samples_maintain(later, Some(later - SLACK_MS))
            .unwrap();
        let remaining: i64 = store
            .with(|conn| conn.query_row("SELECT COUNT(*) FROM samples", [], |row| row.get(0)))
            .unwrap();
        assert_eq!(remaining, 0);

        assert_eq!(store.series_of("dev1").unwrap().len(), 2);
        store.samples_forget_device("dev1").unwrap();
        assert!(store.series_of("dev1").unwrap().is_empty());
    }

    /// Every hourly value of `series` as `(bucket, min, max, avg, count)`.
    fn hours_of(store: &Store, series: i64) -> Vec<(i64, f64, f64, f64, i64)> {
        store
            .with(|conn| {
                let mut statement = conn.prepare(
                    "SELECT bucket, min, max, avg, count FROM rollups
                     WHERE series_id = ?1 AND res = 3600 ORDER BY bucket",
                )?;
                let rows = statement.query_map(params![series], |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                    ))
                })?;
                rows.collect()
            })
            .unwrap()
    }

    /// The beginning of an hour some while ago, for tests that say what lies in which bucket.
    fn an_hour_ago_times(hours: i64) -> i64 {
        floor_to(now_ms(), COARSE_RES_S) - hours * HOUR_MS
    }

    /// One sample a minute for an hour, whose value is the minute.
    fn a_minute_each(series: i64, hour: i64) -> Vec<(i64, i64, f64)> {
        (0..60)
            .map(|minute| (series, hour + minute * 60_000, minute as f64))
            .collect()
    }

    /// The pass used to begin three days back to the minute and put what the
    /// rest of that hour said in the place of the whole hour. With a pass
    /// each hour that happened to every hourly value there was.
    #[test]
    fn an_hourly_value_three_days_old_still_covers_its_whole_hour() {
        let store = Store::in_memory().unwrap();
        let series = store.series_id("dev1", "if.in_bps", "Gi0/1").unwrap();
        let hour = an_hour_ago_times(0);
        store.samples_insert(&a_minute_each(series, hour)).unwrap();

        // Forty minutes past each hour, for as long as a five-minute value is kept and longer.
        for pass in 1..=31 * 24 {
            let at = hour + pass * HOUR_MS + 40 * 60_000;
            store.samples_maintain(at, Some(at - SLACK_MS)).unwrap();
        }
        assert_eq!(hours_of(&store, series), [(hour, 0.0, 59.0, 29.5, 60)]);
        let fine: i64 = store
            .with(|conn| {
                conn.query_row("SELECT COUNT(*) FROM rollups WHERE res = 300", [], |row| {
                    row.get(0)
                })
            })
            .unwrap();
        assert_eq!(fine, 0, "the five-minute values have aged out meanwhile");
    }

    /// The pass looked back six hours and no further, so whatever lay between
    /// the last pass and the end of the working day was dropped with the raw
    /// samples and never seen again.
    #[test]
    fn what_was_measured_just_before_a_long_closing_is_rolled_up_at_the_next_start() {
        let store = Store::in_memory().unwrap();
        let series = store.series_id("dev1", "cpu.pct", "").unwrap();
        let hour = an_hour_ago_times(0);
        store.samples_insert(&a_minute_each(series, hour)).unwrap();
        // The last pass of the day lies in the middle of a five-minute
        // bucket, of which it has so far rolled up nothing.
        let at = hour + 32 * 60_000;
        store.samples_maintain(at, Some(at - SLACK_MS)).unwrap();
        assert!(hours_of(&store, series).is_empty(), "the hour is not over");

        // Ten days off.
        let at = hour + 10 * DAY_MS;
        store.samples_maintain(at, Some(at - SLACK_MS)).unwrap();
        assert_eq!(hours_of(&store, series), [(hour, 0.0, 59.0, 29.5, 60)]);
        let fine: Vec<i64> = store
            .with(|conn| {
                let mut statement = conn.prepare(
                    "SELECT count FROM rollups WHERE series_id = ?1 AND res = 300 ORDER BY bucket",
                )?;
                let rows = statement.query_map(params![series], |row| row.get(0))?;
                rows.collect()
            })
            .unwrap();
        assert_eq!(fine, [5; 12], "every five-minute value is whole as well");
        let raw: i64 = store
            .with(|conn| conn.query_row("SELECT COUNT(*) FROM samples", [], |row| row.get(0)))
            .unwrap();
        assert_eq!(raw, 0);
    }

    /// What earlier versions left: hours that know only their last part,
    /// beside five-minute values nobody ever damaged.
    #[test]
    fn hours_an_earlier_version_cut_short_are_worked_out_again_once() {
        let store = Store::in_memory().unwrap();
        let series = store.series_id("dev1", "if.in_bps", "Gi0/1").unwrap();
        let now = an_hour_ago_times(0) + 40 * 60_000;
        let (old, older, gone) = (
            an_hour_ago_times(20 * 24),
            an_hour_ago_times(29 * 24),
            an_hour_ago_times(60 * 24),
        );
        let hourly = |bucket: i64, min: f64, count: i64| {
            store
                .with(|conn| {
                    conn.execute(
                        "INSERT INTO rollups VALUES (?1, 3600, ?2, ?3, 59.0, 50.0, ?4)",
                        params![series, bucket, min, count],
                    )
                })
                .unwrap();
        };
        let fine = |hour: i64, from: i64| {
            for five in from..12 {
                let low = (five * 5) as f64;
                store
                    .with(|conn| {
                        conn.execute(
                            "INSERT INTO rollups VALUES (?1, 300, ?2, ?3, ?4, ?5, 5)",
                            params![series, hour + five * 300_000, low, low + 4.0, low + 2.0],
                        )
                    })
                    .unwrap();
            }
        };
        hourly(old, 40.0, 20);
        fine(old, 0);
        // An hour at the edge of what is still there: only its end is left,
        // and the stored value knows the whole of it.
        hourly(older, 0.0, 60);
        fine(older, 8);
        // Nothing is left to repair this one from.
        hourly(gone, 40.0, 20);

        store.samples_maintain(now, Some(now - SLACK_MS)).unwrap();
        assert_eq!(
            hours_of(&store, series),
            [
                (gone, 40.0, 59.0, 50.0, 20),
                (older, 0.0, 59.0, 50.0, 60),
                (old, 0.0, 59.0, 29.5, 60),
            ]
        );
    }

    /// serde_json reads numbers the quick way unless it is told otherwise, and
    /// then some come back as the number next to them. A result stored beside
    /// what it was worked out from would no longer follow from it: worked out
    /// again after a restart, it would be another one.
    #[test]
    fn a_number_read_back_from_a_document_is_the_same_to_the_last_bit() {
        let store = Store::in_memory().unwrap();
        // Levels, rates and shares as they are measured: quotients, not round
        // numbers.
        let measured: Vec<f64> = (1..=4000)
            .map(|n| f64::from(n) * 0.1 / 3.0 - 90.0)
            .collect();
        store.put("figures", "a", &measured).unwrap();
        let typed: Vec<f64> = store.get("figures", "a").unwrap().unwrap();
        // The other way a document is read: as a value first.
        let value: serde_json::Value = store.get("figures", "a").unwrap().unwrap();
        let through_a_value: Vec<f64> = serde_json::from_value(value).unwrap();
        for back in [typed, through_a_value] {
            let changed = measured
                .iter()
                .zip(&back)
                .filter(|(before, after)| before.to_bits() != after.to_bits())
                .count();
            assert_eq!(changed, 0, "of {} figures", measured.len());
        }
    }

    #[test]
    fn config_snapshots_deduplicate_and_decompress() {
        let store = Store::in_memory().unwrap();
        let text = "hostname SW1\n!\nvlan 10\n name Staff\n";
        let (first, stored) = store
            .config_insert("dev1", "running", text, "manual", "")
            .unwrap();
        assert!(stored);
        assert_eq!(first.lines, 4);
        let (again, stored) = store
            .config_insert("dev1", "running", text, "scheduled", "")
            .unwrap();
        assert!(!stored, "identical content is not stored twice");
        assert_eq!(again.id, first.id);
        let (second, stored) = store
            .config_insert(
                "dev1",
                "running",
                &format!("{text}vlan 20\n"),
                "post-change",
                "added vlan",
            )
            .unwrap();
        assert!(stored);
        store
            .config_insert("dev1", "startup", text, "manual", "")
            .unwrap();

        let versions = store.config_versions("dev1", Some("running")).unwrap();
        assert_eq!(
            versions
                .iter()
                .map(|version| version.id)
                .collect::<Vec<_>>(),
            vec![second.id, first.id]
        );
        assert_eq!(store.config_versions("dev1", None).unwrap().len(), 3);
        assert_eq!(store.config_get(first.id).unwrap().1, text);
        assert_eq!(
            store
                .config_latest("dev1", "running")
                .unwrap()
                .unwrap()
                .note,
            "added vlan"
        );
        assert_eq!(store.config_get(9_999).unwrap_err().code, "not_found");
        store.config_delete_device("dev1").unwrap();
        assert!(store.config_versions("dev1", None).unwrap().is_empty());
    }
}
