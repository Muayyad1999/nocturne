//! Where findings live between scans.
//!
//! An insight has a life: it appears, it is seen again, somebody dismisses it
//! for a fortnight, it comes back, it goes away. That history is the whole
//! value of a stable id, so it is kept in a table of this feature's own —
//! with the columns a list needs to filter, count and page in SQL, because a
//! campus produces thousands of findings and the UI asks for fifty.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use nocturne_app::store::Store;
use nocturne_app::{AppError, AppResult};
use rusqlite::types::Value as SqlValue;
use rusqlite::{Connection, OptionalExtension, Row, params, params_from_iter};

use crate::model::{Category, Insight, Severity, State};
use crate::readings::{ReadAt, Reading};
use crate::scan::Coverage;
use crate::words;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS insights (
    id              TEXT PRIMARY KEY,
    check_id        TEXT NOT NULL,
    category        TEXT NOT NULL,
    severity        INTEGER NOT NULL,
    device_id       TEXT NOT NULL,
    subject         TEXT NOT NULL,
    state           TEXT NOT NULL,
    first_seen      INTEGER NOT NULL,
    last_seen       INTEGER NOT NULL,
    resolved_at     INTEGER,
    dismissed_until INTEGER,
    lab             INTEGER NOT NULL DEFAULT 0,
    -- How often in a row the check looked at the device and did not find this
    -- problem. Two resolve it, each from a reading of its own where the check
    -- goes by what was collected (`insight_clean`).
    clean_scans     INTEGER NOT NULL DEFAULT 0,
    -- `,id,id,` of the devices at the other end, so a device's list finds the
    -- findings it is only half of.
    related         TEXT NOT NULL DEFAULT ',',
    -- Lowercased device name, subject and title, for free-text search.
    search          TEXT NOT NULL DEFAULT '',
    body            TEXT NOT NULL
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS insights_state ON insights (state, severity DESC, last_seen DESC);
CREATE INDEX IF NOT EXISTS insights_device ON insights (device_id);
CREATE INDEX IF NOT EXISTS insights_check ON insights (check_id, device_id);
-- Since when scans that tried could not judge an open finding.
CREATE TABLE IF NOT EXISTS insight_unjudged (
    insight_id TEXT PRIMARY KEY,
    since      INTEGER NOT NULL,
    -- When the reading was taken that first lacked the thing it is about.
    -- NULL while that is there, or nobody can say.
    missing_at INTEGER
) WITHOUT ROWID;
-- What the first scan without an open finding went by: when each document of
-- it was read. The next look that counts is at later ones. No row for one that
-- samples or log lines decide.
CREATE TABLE IF NOT EXISTS insight_clean (
    insight_id TEXT PRIMARY KEY,
    reading    TEXT NOT NULL
) WITHOUT ROWID;
-- The findings this feature has an alert out for. Kept apart from the
-- findings, because the alert outlives them until somebody was told that it
-- ended: a clear that fails is tried again from here.
CREATE TABLE IF NOT EXISTS insight_alerts (
    insight_id TEXT PRIMARY KEY,
    -- The severity it was raised with.
    severity   INTEGER NOT NULL,
    -- What the first scan went by that found it less severe than an alert
    -- needs: when each document of it was read. NULL while it is not.
    below      TEXT
) WITHOUT ROWID;
-- What each check could say about each device, the last time a scan asked.
CREATE TABLE IF NOT EXISTS insight_coverage (
    check_id   TEXT NOT NULL,
    device_id  TEXT NOT NULL,
    scanned_at INTEGER NOT NULL,
    -- NULL: it reached a verdict.
    reason     TEXT,
    PRIMARY KEY (check_id, device_id)
) WITHOUT ROWID;
";

/// How long an open finding is kept while every scan that tries to judge it
/// cannot. Long enough for a device that is being repaired to come back, and
/// short enough that the list does not fill with things nobody can say
/// anything about.
const UNJUDGED_FOR_MS: i64 = 7 * 86_400_000;
/// The most that the time between two scans counts of it. Nobody tried while
/// Nocturne was closed for a fortnight, and the first scan after that, which
/// comes before most devices were read again, would end what it finds again a
/// minute later — and the alert with it.
const PAUSE_MS: i64 = 86_400_000;

/// Why a finding that was simply not there any more is over: one that goes by
/// samples or log lines…
const NOT_FOUND_AGAIN: &str = "two scans in a row looked and did not find it any more";
/// …and one that goes by what was collected.
const NOT_READ_AGAIN: &str = "two readings in a row did not show it any more";

/// Why one is over that nobody looks for any more.
pub(crate) const CHECK_OFF: &str = "the check that looks for it was switched off";

/// Why one that the last reading did not show is not over yet.
const NOT_READ_SINCE: &str = "the last reading did not show it, and not everything that tells was \
     read again since";

pub(crate) fn init(store: &Store) -> AppResult<()> {
    store.with(|conn| conn.execute_batch(SCHEMA))
}

fn row_to_insight(row: &Row<'_>) -> rusqlite::Result<Insight> {
    let body: String = row.get(0)?;
    serde_json::from_str(&body).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })
}

fn search_text(insight: &Insight) -> String {
    format!(
        "{} {} {} {}",
        insight.device, insight.subject, insight.title, insight.check
    )
    .to_lowercase()
}

fn related_text(insight: &Insight) -> String {
    let mut text = String::from(",");
    for related in &insight.related {
        text.push_str(&related.device_id);
        text.push(',');
    }
    text
}

fn write(conn: &Connection, insight: &Insight, clean_scans: u32) -> rusqlite::Result<()> {
    let body = serde_json::to_string(insight)
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    conn.execute(
        "INSERT INTO insights (id, check_id, category, severity, device_id, subject, state,
             first_seen, last_seen, resolved_at, dismissed_until, lab, clean_scans, related, search, body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)
         ON CONFLICT (id) DO UPDATE SET
             severity = excluded.severity, state = excluded.state, subject = excluded.subject,
             first_seen = excluded.first_seen, last_seen = excluded.last_seen,
             resolved_at = excluded.resolved_at, dismissed_until = excluded.dismissed_until,
             lab = excluded.lab, clean_scans = excluded.clean_scans, related = excluded.related,
             search = excluded.search, body = excluded.body",
        params![
            insight.id,
            insight.check,
            insight.category.as_str(),
            insight.severity.rank(),
            insight.device_id,
            insight.subject,
            insight.state.as_str(),
            insight.first_seen,
            insight.last_seen,
            insight.resolved_at,
            insight.dismissed_until,
            insight.lab as i64,
            clean_scans,
            related_text(insight),
            search_text(insight),
            body,
        ],
    )?;
    Ok(())
}

/// One check's result for one scan, ready for the ledger.
#[derive(Default)]
pub(crate) struct Outcome {
    pub check: &'static str,
    pub found: Vec<Insight>,
    /// Devices the check reached a verdict for. Only these may have a finding
    /// of theirs counted as clean — a device that dropped out of collection
    /// never resolves its own open findings.
    pub evaluated: BTreeSet<String>,
    /// Why there was none for the others.
    pub skipped: BTreeMap<String, &'static str>,
    /// Of those, the devices with nothing the check could be about any more.
    pub nothing: BTreeMap<String, &'static str>,
    /// Insight ids of the subjects judged by themselves, on any device.
    pub judged: BTreeSet<String>,
    /// Of those, the ones a log line decided, whatever the check goes by.
    pub proven: BTreeSet<String>,
    /// Insight ids of the subjects the check could not judge on a device it
    /// otherwise decided for. Their findings are not counted clean either.
    pub undecided: BTreeSet<String>,
    /// Insight ids of findings that are still true though not found anew.
    pub standing: BTreeSet<String>,
    /// Insight ids of findings about something that is gone, and why.
    pub over: BTreeMap<String, String>,
    /// Insight ids of findings about something the last reading did not
    /// have, and when that reading was taken.
    pub missing: BTreeMap<String, i64>,
}

/// What a scan looked at.
pub(crate) struct Scan<'a> {
    pub now: i64,
    /// The devices it was about. A check may have judged a port of another
    /// one — the far end of a link — and nothing else over there.
    pub targets: &'a BTreeSet<String>,
    /// Every device it could have been about: what is not one of them any
    /// more leaves the coverage.
    pub known: &'a BTreeSet<String>,
    /// When what the checks went by was read.
    pub read_at: &'a ReadAt,
    pub outcomes: &'a [Outcome],
    /// Checks that were switched off or kept from running, whose earlier
    /// answers are about settings that may have changed since.
    pub void: &'a [&'static str],
}

/// What a scan changed, for the event and for the job's result.
#[derive(Debug, Default)]
pub(crate) struct Changed {
    pub opened: Vec<Insight>,
    pub resolved: Vec<Insight>,
    /// Open findings after the scan.
    pub open: Vec<Insight>,
}

/// What a scan makes of an open finding it did not find again.
enum Fate {
    /// It was not this scan's to judge.
    Untouched,
    Stands,
    Clean(&'static str),
    Unjudged(&'static str),
    Missing(i64),
    Over(String),
}

/// What a scan that looked and did not find it means for a finding. Scanning
/// the same data again is not another look at the network, however often.
fn clean(
    conn: &Connection,
    insight: &Insight,
    reason: &'static str,
    clean_scans: u32,
    outcome: &Outcome,
    scan: &Scan<'_>,
) -> rusqlite::Result<Fate> {
    let reading = reading_of(insight, outcome, scan);
    if reading.is_empty() {
        return Ok(if clean_scans >= 1 {
            Fate::Over(reason.to_string())
        } else {
            Fate::Clean(reason)
        });
    }
    // None as well where an older version counted the first: nobody knows
    // what that one went by.
    let Some(first) = first_without(conn, &insight.id)? else {
        keep_first_without(conn, &insight.id, &reading)?;
        return Ok(Fate::Clean(reason));
    };
    if !reading.is_after(&first) {
        return Ok(Fate::Unjudged(NOT_READ_SINCE));
    }
    Ok(Fate::Over(
        if reason == NOT_FOUND_AGAIN {
            NOT_READ_AGAIN
        } else {
            reason
        }
        .to_string(),
    ))
}

fn fate(insight: &Insight, outcome: &Outcome, scan: &Scan<'_>) -> Fate {
    let id = insight.id.as_str();
    let device = insight.device_id.as_str();
    if let Some(why) = outcome.over.get(id) {
        return Fate::Over(why.clone());
    }
    if let Some(at) = outcome.missing.get(id) {
        return Fate::Missing(*at);
    }
    if outcome.standing.contains(id) {
        return Fate::Stands;
    }
    if outcome.undecided.contains(id) {
        return Fate::Unjudged("what it is about could not be judged");
    }
    if outcome.judged.contains(id) {
        return Fate::Clean(NOT_FOUND_AGAIN);
    }
    if !scan.targets.contains(device) {
        return Fate::Untouched;
    }
    if outcome.evaluated.contains(device) {
        return Fate::Clean(NOT_FOUND_AGAIN);
    }
    if let Some(reason) = outcome.nothing.get(device) {
        return Fate::Clean(reason);
    }
    Fate::Unjudged(
        outcome
            .skipped
            .get(device)
            .copied()
            .unwrap_or("the device could not be judged"),
    )
}

/// What the verdict on a finding was reached from.
fn reading_of(insight: &Insight, outcome: &Outcome, scan: &Scan<'_>) -> Reading {
    if outcome.proven.contains(&insight.id) {
        return Reading::default();
    }
    Reading::behind(insight, scan.read_at)
}

/// What the first scan without the finding went by, if that is known.
fn first_without(conn: &Connection, id: &str) -> rusqlite::Result<Option<Reading>> {
    let stored: Option<String> = conn
        .prepare_cached("SELECT reading FROM insight_clean WHERE insight_id = ?1")?
        .query_row(params![id], |row| row.get(0))
        .optional()?;
    Ok(stored.and_then(|text| serde_json::from_str(&text).ok()))
}

fn keep_first_without(conn: &Connection, id: &str, reading: &Reading) -> rusqlite::Result<()> {
    let text = serde_json::to_string(reading)
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    conn.prepare_cached(
        "INSERT INTO insight_clean (insight_id, reading) VALUES (?1, ?2)
         ON CONFLICT (insight_id) DO UPDATE SET reading = excluded.reading",
    )?
    .execute(params![id, text])?;
    Ok(())
}

/// It is there, or over: the next time it is not found is the first again.
fn forget_first_without(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.prepare_cached("DELETE FROM insight_clean WHERE insight_id = ?1")?
        .execute(params![id])?;
    Ok(())
}

fn end(
    conn: &Connection,
    insight: &mut Insight,
    now: i64,
    why: String,
    clean_scans: u32,
) -> rusqlite::Result<()> {
    insight.state = State::Resolved;
    insight.resolved_at = Some(now);
    insight.ended = Some(why);
    insight.not_found_at = None;
    insight.not_found_in.clear();
    judged(conn, &insight.id)?;
    forget_first_without(conn, &insight.id)?;
    write(conn, insight, clean_scans)
}

/// A scan could say something about this finding after all.
fn judged(conn: &Connection, id: &str) -> rusqlite::Result<()> {
    conn.prepare_cached("DELETE FROM insight_unjudged WHERE insight_id = ?1")?
        .execute(params![id])?;
    Ok(())
}

/// Fold a scan's results into the ledger: new findings appear, findings seen
/// again keep their identity and history, and findings that two readings in a
/// row did not show resolve.
///
/// What a scan found, and the coverage it found it under, are stored together.
///
/// The coverage is written in the same transaction on purpose. It used to be
/// written after this function returned, which left a window — the whole of
/// it — in which `insights.list` already answered with findings while
/// `insights.coverage` still said nothing had ever been scanned. That is the
/// one contradiction this crate exists to prevent: the screen tells "nothing
/// is wrong" from "nobody looked" by exactly that field, so for a moment it
/// could show findings from a scan that never happened. An event-driven
/// reader never saw it, because `insights.changed` is published after both
/// writes, but anything that polled could. CI caught it.
///
/// `report` makes the coverage of what is now known about every device, which
/// is more than what this scan looked at ([`Examined`]).
pub(crate) fn reconcile(
    store: &Store,
    scan: &Scan<'_>,
    report: impl FnOnce(&Examined) -> Coverage,
) -> AppResult<(Changed, Coverage)> {
    let now = scan.now;
    let mut changed = Changed::default();
    let coverage = store.transaction(|tx| {
        leave_out_the_pause(tx, now)?;
        for outcome in scan.outcomes {
            let found_ids: BTreeSet<&str> = outcome
                .found
                .iter()
                .map(|insight| insight.id.as_str())
                .collect();

            for insight in &outcome.found {
                let existing: Option<String> = tx
                    .query_row(
                        "SELECT body FROM insights WHERE id = ?1",
                        params![insight.id],
                        |row| row.get(0),
                    )
                    .optional()?;
                // A row that cannot be read is replaced, as if it were new.
                let existing = existing.and_then(|body| serde_json::from_str::<Insight>(&body).ok());
                let mut insight = insight.clone();
                insight.last_seen = now;
                judged(tx, &insight.id)?;
                forget_first_without(tx, &insight.id)?;
                let Some(previous) = existing else {
                    insight.first_seen = now;
                    insight.occurrences = 1;
                    insight.state = State::Open;
                    write(tx, &insight, 0)?;
                    changed.opened.push(insight);
                    continue;
                };
                insight.first_seen = previous.first_seen;
                insight.occurrences = previous.occurrences;
                let dismissal_holds = previous.state == State::Dismissed
                    && previous.dismissed_until.is_none_or(|until| until > now);
                if dismissal_holds {
                    insight.state = State::Dismissed;
                    insight.dismissed_until = previous.dismissed_until;
                    insight.dismissed_at = previous.dismissed_at;
                    insight.dismiss_note = previous.dismiss_note;
                    write(tx, &insight, 0)?;
                    continue;
                }
                // A resolved problem that is back, or a dismissal that has
                // run out, is a new occurrence.
                let returning = previous.state != State::Open;
                insight.state = State::Open;
                if returning {
                    insight.occurrences = insight.occurrences.saturating_add(1);
                }
                write(tx, &insight, 0)?;
                if returning {
                    changed.opened.push(insight);
                }
            }

            // Findings of this check that were not found this time.
            let mut statement = tx.prepare(
                "SELECT body, clean_scans FROM insights
                 WHERE check_id = ?1 AND state != 'resolved'",
            )?;
            let rows = statement
                .query_map(params![outcome.check], |row| {
                    Ok((row_to_insight(row)?, row.get::<_, u32>(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            drop(statement);
            for (mut insight, clean_scans) in rows {
                if found_ids.contains(insight.id.as_str()) {
                    continue;
                }
                let mut fate = fate(&insight, outcome, scan);
                if let Fate::Clean(reason) = fate {
                    fate = clean(tx, &insight, reason, clean_scans, outcome, scan)?;
                }
                let missing_at = match fate {
                    Fate::Missing(at) => Some(at),
                    _ => None,
                };
                match fate {
                    Fate::Untouched => {}
                    Fate::Stands => {
                        insight.last_seen = now;
                        // Nothing will find it anew, so a dismissal that has
                        // run out is noticed here or never.
                        let returning = insight.state == State::Dismissed
                            && insight.dismissed_until.is_some_and(|until| until <= now);
                        if returning {
                            insight.state = State::Open;
                            insight.dismissed_until = None;
                            insight.dismissed_at = None;
                            insight.dismiss_note = None;
                            insight.occurrences = insight.occurrences.saturating_add(1);
                        }
                        insight.not_found_at = None;
                        insight.not_found_in.clear();
                        judged(tx, &insight.id)?;
                        forget_first_without(tx, &insight.id)?;
                        write(tx, &insight, 0)?;
                        if returning {
                            changed.opened.push(insight);
                        }
                    }
                    Fate::Over(why) => {
                        end(tx, &mut insight, now, why, 2)?;
                        changed.resolved.push(insight);
                    }
                    Fate::Clean(_) => {
                        let reading = reading_of(&insight, outcome, scan);
                        insight.not_found_at = reading.oldest();
                        insight.not_found_in = reading.sources();
                        judged(tx, &insight.id)?;
                        write(tx, &insight, 1)?;
                    }
                    Fate::Missing(_) | Fate::Unjudged(_) => {
                        let reason = match fate {
                            Fate::Unjudged(reason) => reason,
                            _ => "what it is about was missing when its device was last read",
                        };
                        tx.execute(
                            "INSERT INTO insight_unjudged (insight_id, since, missing_at)
                             VALUES (?1, ?2, ?3)
                             ON CONFLICT (insight_id) DO UPDATE SET missing_at = excluded.missing_at",
                            params![insight.id, now, missing_at],
                        )?;
                        let since: i64 = tx.query_row(
                            "SELECT since FROM insight_unjudged WHERE insight_id = ?1",
                            params![insight.id],
                            |row| row.get(0),
                        )?;
                        // What somebody dismissed is off the list already, and
                        // ending it would lose the decision.
                        if insight.state == State::Open && now - since >= UNJUDGED_FOR_MS {
                            let why = format!(
                                "no scan since {} could say whether it is still so ({reason}), \
                                 so it is not kept open any longer; it comes back if it is found \
                                 again",
                                words::utc(since)
                            );
                            end(tx, &mut insight, now, why, 0)?;
                            changed.resolved.push(insight);
                        }
                    }
                }
            }
        }
        examined(tx, scan)?;
        let coverage = report(&Examined::read(tx)?);
        let stored = serde_json::to_string(&coverage)
            .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
        tx.execute(
            "INSERT INTO kv (key, value) VALUES (?1, ?2) \
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params!["insights.coverage", stored],
        )?;
        Ok(coverage)
    })?;

    changed.open = store.with(|conn| {
        let mut statement = conn.prepare(
            "SELECT body FROM insights WHERE state = 'open' ORDER BY severity DESC, last_seen DESC",
        )?;
        let rows = statement.query_map([], row_to_insight)?;
        rows.collect()
    })?;
    Ok((changed, coverage))
}

/// Take the time in which no scan ran, beyond [`PAUSE_MS`], out of the week an
/// open finding has to be judged in.
fn leave_out_the_pause(tx: &Connection, now: i64) -> rusqlite::Result<()> {
    let coverage: Option<String> = tx
        .query_row(
            "SELECT value FROM kv WHERE key = 'insights.coverage'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    let last = coverage
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|coverage| coverage["scanned_at"].as_i64());
    let pause = last.map_or(0, |last| now - last - PAUSE_MS);
    if pause > 0 {
        tx.execute(
            "UPDATE insight_unjudged SET since = since + ?1",
            params![pause],
        )?;
    }
    Ok(())
}

/// Keep what every check said about the devices of this scan, and nothing
/// about what is gone. What it said about the others stays: a scan of one
/// device, which is what follows every collection, is not a smaller look at
/// the network than the full one before it.
fn examined(tx: &Connection, scan: &Scan<'_>) -> rusqlite::Result<()> {
    let listed: Vec<String> = tx
        .prepare_cached("SELECT DISTINCT device_id FROM insight_coverage")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for device_id in listed.iter().filter(|id| !scan.known.contains(*id)) {
        tx.execute(
            "DELETE FROM insight_coverage WHERE device_id = ?1",
            params![device_id],
        )?;
    }
    for check in scan.void {
        tx.execute(
            "DELETE FROM insight_coverage WHERE check_id = ?1",
            params![check],
        )?;
    }
    let mut statement = tx.prepare(
        "INSERT INTO insight_coverage (check_id, device_id, scanned_at, reason)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (check_id, device_id) DO UPDATE SET
             scanned_at = excluded.scanned_at, reason = excluded.reason",
    )?;
    for outcome in scan.outcomes {
        for device_id in scan.targets {
            let reason = (!outcome.evaluated.contains(device_id)).then(|| {
                outcome
                    .skipped
                    .get(device_id)
                    .copied()
                    .unwrap_or("the check said nothing about it")
            });
            statement.execute(params![outcome.check, device_id, scan.now, reason])?;
        }
    }
    Ok(())
}

/// What one check has said about the devices, each at its last scan.
#[derive(Clone, Debug, Default)]
pub(crate) struct CheckExamined {
    pub evaluated: usize,
    /// `(reason, devices)`, most devices first.
    pub reasons: Vec<(String, usize)>,
    pub newest: i64,
    pub oldest: i64,
}

/// What every check has said about every device, each at its last scan.
#[derive(Clone, Debug, Default)]
pub(crate) struct Examined {
    pub checks: BTreeMap<String, CheckExamined>,
    /// Findings the last look at their device still saw, dismissed ones too.
    pub findings: BTreeMap<String, usize>,
}

impl Examined {
    fn read(conn: &Connection) -> rusqlite::Result<Examined> {
        let mut examined = Examined::default();
        let rows: Vec<(String, Option<String>, usize, i64, i64)> = conn
            .prepare_cached(
                "SELECT check_id, reason, COUNT(*), MAX(scanned_at), MIN(scanned_at)
                 FROM insight_coverage GROUP BY check_id, reason
                 ORDER BY check_id, COUNT(*) DESC, reason",
            )?
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get::<_, i64>(2)?.max(0) as usize,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?;
        for (check, reason, devices, newest, oldest) in rows {
            let entry = examined
                .checks
                .entry(check)
                .or_insert_with(|| CheckExamined {
                    newest,
                    oldest,
                    ..CheckExamined::default()
                });
            entry.newest = entry.newest.max(newest);
            entry.oldest = entry.oldest.min(oldest);
            match reason {
                None => entry.evaluated += devices,
                Some(reason) => entry.reasons.push((reason, devices)),
            }
        }
        examined.findings = count_findings(conn)?;
        Ok(examined)
    }
}

/// How many findings each check has, dismissed ones too.
pub(crate) fn findings_by_check(store: &Store) -> AppResult<BTreeMap<String, usize>> {
    store.with(count_findings)
}

fn count_findings(conn: &Connection) -> rusqlite::Result<BTreeMap<String, usize>> {
    // `clean_scans`: one that the last scan of its device did not see is on
    // its way out, and not something that scan found. One of a device the
    // scans leave out (`include_lab`) is not theirs either.
    conn.prepare_cached(
        "SELECT check_id, COUNT(*) FROM insights
         WHERE state != 'resolved' AND clean_scans = 0
           AND device_id IN (SELECT device_id FROM insight_coverage)
         GROUP BY check_id",
    )?
    .query_map([], |row| {
        Ok((row.get(0)?, row.get::<_, i64>(1)?.max(0) as usize))
    })?
    .collect()
}

pub(crate) fn get(store: &Store, id: &str) -> AppResult<Insight> {
    let found: Option<Insight> = store.with(|conn| {
        conn.query_row(
            "SELECT body FROM insights WHERE id = ?1",
            params![id],
            row_to_insight,
        )
        .optional()
    })?;
    found.ok_or_else(|| AppError::not_found(format!("insight `{id}`")))
}

pub(crate) fn save(store: &Store, insight: &Insight) -> AppResult<()> {
    store.with(|conn| {
        // One that somebody opened again has the two scans before it that any
        // open finding has, whatever ended it the last time.
        let clean: u32 = match insight.state {
            State::Open => {
                // And the week in which a scan may come to judge it.
                judged(conn, &insight.id)?;
                forget_first_without(conn, &insight.id)?;
                0
            }
            _ => conn
                .query_row(
                    "SELECT clean_scans FROM insights WHERE id = ?1",
                    params![insight.id],
                    |row| row.get(0),
                )
                .optional()?
                .unwrap_or(0),
        };
        write(conn, insight, clean)
    })
}

/// What a list is being narrowed to.
#[derive(Clone, Debug, Default)]
pub(crate) struct Filter {
    pub state: Option<String>,
    pub severity: Option<Severity>,
    pub category: Option<Category>,
    pub check: Option<String>,
    pub device_id: Option<String>,
    pub query: Option<String>,
    pub include_lab: bool,
}

fn where_clause(filter: &Filter) -> (String, Vec<SqlValue>) {
    let mut sql = String::from(" WHERE 1=1");
    let mut args: Vec<SqlValue> = Vec::new();
    if let Some(state) = &filter.state {
        sql.push_str(" AND state = ?");
        args.push(state.clone().into());
    }
    if let Some(severity) = filter.severity {
        sql.push_str(" AND severity >= ?");
        args.push(severity.rank().into());
    }
    if let Some(category) = filter.category {
        sql.push_str(" AND category = ?");
        args.push(category.as_str().to_string().into());
    }
    if let Some(check) = &filter.check {
        sql.push_str(" AND check_id = ?");
        args.push(check.clone().into());
    }
    if let Some(device_id) = &filter.device_id {
        // The owner of the finding, or the device at the other end of it.
        sql.push_str(" AND (device_id = ? OR related LIKE '%,' || ? || ',%')");
        args.push(device_id.clone().into());
        args.push(device_id.clone().into());
    }
    if let Some(query) = filter
        .query
        .as_deref()
        .filter(|text| !text.trim().is_empty())
    {
        sql.push_str(" AND search LIKE ? ESCAPE '\\'");
        let pattern = format!(
            "%{}%",
            query
                .trim()
                .to_lowercase()
                .replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        args.push(pattern.into());
    }
    if !filter.include_lab {
        sql.push_str(" AND lab = 0");
    }
    (sql, args)
}

/// A page of findings, worst first, with the cursor for the next page.
pub(crate) fn page(
    store: &Store,
    filter: &Filter,
    cursor: Option<&str>,
    limit: usize,
) -> AppResult<(Vec<Insight>, Option<String>)> {
    let (mut sql, mut args) = where_clause(filter);
    if let Some(cursor) = cursor {
        let parts: Vec<&str> = cursor.split(':').collect();
        let (Some(severity), Some(last_seen), Some(id)) = (
            parts.first().and_then(|part| part.parse::<i64>().ok()),
            parts.get(1).and_then(|part| part.parse::<i64>().ok()),
            parts.get(2),
        ) else {
            return Err(AppError::invalid("that cursor is not one of ours"));
        };
        sql.push_str(
            " AND (severity < ? OR (severity = ? AND (last_seen < ? OR (last_seen = ? AND id > ?))))",
        );
        args.push(severity.into());
        args.push(severity.into());
        args.push(last_seen.into());
        args.push(last_seen.into());
        args.push((*id).to_string().into());
    }
    sql.push_str(" ORDER BY severity DESC, last_seen DESC, id ASC LIMIT ?");
    args.push((limit as i64 + 1).into());

    let mut rows: Vec<Insight> = store.with(|conn| {
        let mut statement = conn.prepare(&format!("SELECT body FROM insights{sql}"))?;
        let rows = statement.query_map(params_from_iter(args.iter()), row_to_insight)?;
        rows.collect()
    })?;
    let next = (rows.len() > limit).then(|| {
        rows.truncate(limit);
        let last = rows.last().expect("a page with a last row");
        format!("{}:{}:{}", last.severity.rank(), last.last_seen, last.id)
    });
    Ok((rows, next))
}

/// How many findings there are per severity and per category.
pub(crate) fn counts(
    store: &Store,
    filter: &Filter,
) -> AppResult<(BTreeMap<String, u64>, BTreeMap<String, u64>)> {
    let (sql, args) = where_clause(filter);
    let mut by_severity: BTreeMap<String, u64> = Severity::ALL
        .iter()
        .map(|severity| (severity.as_str().to_string(), 0))
        .collect();
    let mut by_category: BTreeMap<String, u64> = Category::ALL
        .iter()
        .map(|category| (category.as_str().to_string(), 0))
        .collect();
    let rows: Vec<(i64, String, u64)> = store.with(|conn| {
        let mut statement = conn.prepare(&format!(
            "SELECT severity, category, COUNT(*) FROM insights{sql} GROUP BY severity, category"
        ))?;
        let rows = statement.query_map(params_from_iter(args.iter()), |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get::<_, i64>(2)?.max(0) as u64,
            ))
        })?;
        rows.collect()
    })?;
    for (severity, category, count) in rows {
        *by_severity
            .entry(Severity::from_rank(severity).as_str().to_string())
            .or_insert(0) += count;
        *by_category.entry(category).or_insert(0) += count;
    }
    Ok((by_severity, by_category))
}

/// An open or dismissed finding as a check sees it: what it is about.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Held {
    pub id: String,
    pub subject: String,
    /// When the first of the readings was taken that lacked it, if the last
    /// one did.
    pub missing_at: Option<i64>,
    /// The devices at the other end of it.
    pub related: Vec<String>,
}

/// The findings that are not over, by check and device.
pub(crate) type Holds = HashMap<(String, String), Vec<Held>>;

pub(crate) fn held(store: &Store) -> AppResult<Holds> {
    let rows: Vec<(String, String, Held)> = store.with(|conn| {
        conn.prepare_cached(
            "SELECT check_id, device_id, id, subject, missing_at, related FROM insights
             LEFT JOIN insight_unjudged ON insight_id = id
             WHERE state != 'resolved'",
        )?
        .query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                Held {
                    id: row.get(2)?,
                    subject: row.get(3)?,
                    missing_at: row.get(4)?,
                    related: row
                        .get::<_, String>(5)?
                        .split(',')
                        .filter(|id| !id.is_empty())
                        .map(str::to_string)
                        .collect(),
                },
            ))
        })?
        .collect()
    })?;
    let mut holds = Holds::new();
    for (check, device_id, held) in rows {
        holds.entry((check, device_id)).or_default().push(held);
    }
    Ok(holds)
}

/// The devices that own a finding one of `device_ids` is the other half of.
/// New data about a device can end such a finding, and only a scan of its
/// owner can say so.
pub(crate) fn owners_of_shared(store: &Store, device_ids: &[String]) -> AppResult<Vec<String>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT DISTINCT device_id FROM insights
             WHERE state != 'resolved' AND related LIKE '%,' || ?1 || ',%'",
        )?;
        let mut owners: BTreeSet<String> = BTreeSet::new();
        for device_id in device_ids {
            for owner in statement.query_map(params![device_id], |row| row.get::<_, String>(0))? {
                owners.insert(owner?);
            }
        }
        Ok(owners
            .into_iter()
            .filter(|owner| !device_ids.contains(owner))
            .collect())
    })
}

/// A device has left the inventory: its findings go with it. One that another
/// device shares with it loses that end, and is over when it was the last.
/// What somebody dismissed stays dismissed. Returns the devices whose
/// findings changed, to be looked at again.
pub(crate) fn forget_device(store: &Store, device_id: &str, now: i64) -> AppResult<Vec<String>> {
    store.transaction(|tx| {
        for sql in [
            "DELETE FROM insight_unjudged WHERE insight_id IN
                 (SELECT id FROM insights WHERE device_id = ?1)",
            "DELETE FROM insight_clean WHERE insight_id IN
                 (SELECT id FROM insights WHERE device_id = ?1)",
            "DELETE FROM insights WHERE device_id = ?1",
            "DELETE FROM insight_coverage WHERE device_id = ?1",
        ] {
            tx.execute(sql, params![device_id])?;
        }
        let mut statement = tx.prepare(
            "SELECT body, clean_scans FROM insights
             WHERE state != 'resolved' AND related LIKE '%,' || ?1 || ',%'",
        )?;
        let shared = statement
            .query_map(params![device_id], |row| {
                Ok((row_to_insight(row)?, row.get::<_, u32>(1)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut owners = BTreeSet::new();
        for (mut insight, clean_scans) in shared {
            let name = insight
                .related
                .iter()
                .find(|related| related.device_id == device_id)
                .map(|related| related.device.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "the other device".to_string());
            insight
                .related
                .retain(|related| related.device_id != device_id);
            owners.insert(insight.device_id.clone());
            if insight.related.is_empty() && insight.state == State::Open {
                let why = format!("{name} is not in the inventory any more");
                end(tx, &mut insight, now, why, 2)?;
            } else {
                write(tx, &insight, clean_scans)?;
            }
        }
        Ok(owners.into_iter().collect())
    })
}

/// As [`forget_device`], for every device the ledger knows and the inventory
/// does not: the event that said so may have been missed.
pub(crate) fn forget_missing(
    store: &Store,
    inventory: &BTreeSet<String>,
    now: i64,
) -> AppResult<()> {
    let listed: Vec<(String, String)> = store.with(|conn| {
        // What is over stays as it was, the name of a device long gone too.
        conn.prepare_cached(
            "SELECT DISTINCT device_id, CASE state WHEN 'resolved' THEN ',' ELSE related END
             FROM insights",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
    })?;
    let missing: BTreeSet<&str> = listed
        .iter()
        .flat_map(|(device_id, related)| {
            std::iter::once(device_id.as_str()).chain(related.split(','))
        })
        .filter(|id| !id.is_empty() && !inventory.contains(*id))
        .collect();
    for device_id in missing {
        forget_device(store, device_id, now)?;
    }
    Ok(())
}

/// End the open findings of checks that are switched off: nobody is looking
/// any more, and a list of what was wrong when somebody last did is not a list
/// of what is wrong. `seen_before` keeps what was found since — by somebody
/// who ran a switched-off check by hand.
pub(crate) fn end_switched_off(
    store: &Store,
    checks: &[&'static str],
    seen_before: i64,
    now: i64,
) -> AppResult<usize> {
    store.transaction(|tx| {
        let mut ended = 0;
        for check in checks {
            let rows: Vec<Insight> = tx
                .prepare_cached(
                    "SELECT body FROM insights
                     WHERE check_id = ?1 AND state = 'open' AND last_seen < ?2",
                )?
                .query_map(params![check, seen_before], row_to_insight)?
                .collect::<rusqlite::Result<_>>()?;
            for mut insight in rows {
                end(tx, &mut insight, now, CHECK_OFF.to_string(), 2)?;
                ended += 1;
            }
        }
        Ok(ended)
    })
}

/// Open findings at least this severe, worst first.
pub(crate) fn open_from(store: &Store, severity: Severity) -> AppResult<Vec<Insight>> {
    store.with(|conn| {
        conn.prepare_cached(
            "SELECT body FROM insights WHERE state = 'open' AND severity >= ?1
             ORDER BY severity DESC, first_seen, id",
        )?
        .query_map(params![severity.rank()], row_to_insight)?
        .collect()
    })
}

/// A finding that was said to somebody.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Told {
    pub severity: Severity,
    /// What the first scan went by that found it less severe than an alert
    /// needs, if the last one that judged it did.
    pub below: Option<Reading>,
}

pub(crate) fn told(store: &Store) -> AppResult<BTreeMap<String, Told>> {
    store.with(|conn| {
        conn.prepare_cached("SELECT insight_id, severity, below FROM insight_alerts")?
            .query_map([], |row| {
                let below: Option<String> = row.get(2)?;
                Ok((
                    row.get(0)?,
                    Told {
                        severity: Severity::from_rank(row.get(1)?),
                        below: below.and_then(|text| serde_json::from_str(&text).ok()),
                    },
                ))
            })?
            .collect()
    })
}

pub(crate) fn tell(store: &Store, id: &str, told: &Told) -> AppResult<()> {
    let below = told.below.as_ref().map(serde_json::to_string).transpose()?;
    store.with(|conn| {
        conn.execute(
            "INSERT INTO insight_alerts (insight_id, severity, below) VALUES (?1, ?2, ?3)
             ON CONFLICT (insight_id) DO UPDATE SET
                 severity = excluded.severity, below = excluded.below",
            params![id, told.severity.rank(), below],
        )
    })?;
    Ok(())
}

pub(crate) fn untell(store: &Store, id: &str) -> AppResult<()> {
    store.with(|conn| {
        conn.execute(
            "DELETE FROM insight_alerts WHERE insight_id = ?1",
            params![id],
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Finding, Related};
    use crate::readings::Source;

    fn insight(check: &'static str, device_id: &str, subject: &str, severity: Severity) -> Insight {
        let finding = Finding::new(check, device_id, subject, format!("{subject} is wrong"));
        crate::scan::to_insight(&finding, Category::Physical, severity, "SW1", false, 100)
    }

    fn store() -> Store {
        let store = Store::in_memory().unwrap();
        init(&store).unwrap();
        store
    }

    fn coverage_at(scanned_at: i64) -> Coverage {
        Coverage {
            scanned_at,
            devices: 1,
            scanned: 1,
            full_at: Some(scanned_at),
            oldest_at: Some(scanned_at),
            link_source: "neighbors".into(),
            links: 0,
            checks: Vec::new(),
            missing_sources: Vec::new(),
            took_ms: 1,
            settings_problems: Vec::new(),
        }
    }

    fn set(ids: &[&str]) -> BTreeSet<String> {
        ids.iter().map(ToString::to_string).collect()
    }

    /// A scan of `targets` out of the devices `a`, `b` and `c`.
    fn scan_of(
        store: &Store,
        now: i64,
        targets: &[&str],
        outcomes: &[Outcome],
    ) -> (Changed, Examined) {
        let mut seen = Examined::default();
        let (changed, _) = super::reconcile(
            store,
            &Scan {
                now,
                targets: &set(targets),
                known: &set(&["a", "b", "c"]),
                read_at: &ReadAt::new(),
                outcomes,
                void: &[],
            },
            |examined| {
                seen = examined.clone();
                coverage_at(now)
            },
        )
        .unwrap();
        (changed, seen)
    }

    /// The tests below are about findings of the device `a`, so they say
    /// nothing about the rest of a scan.
    fn reconcile(store: &Store, now: i64, outcomes: &[Outcome]) -> AppResult<Changed> {
        Ok(scan_of(store, now, &["a"], outcomes).0)
    }

    /// Findings and the coverage they were found under are stored together,
    /// so no reader can ever see one without the other. Before they shared a
    /// transaction, `insights.list` answered with findings while
    /// `insights.coverage` still said nothing had been scanned — the exact
    /// contradiction between "nothing is wrong" and "nobody looked" that this
    /// crate is built to avoid.
    #[test]
    fn the_coverage_lands_with_the_findings_and_not_after_them() {
        let store = store();
        assert!(
            store
                .kv_get::<Coverage>("insights.coverage")
                .unwrap()
                .is_none(),
            "nothing has been scanned yet"
        );

        let found = insight("duplex_mismatch", "a", "Gi0/1", Severity::High);
        let changed = reconcile(
            &store,
            1_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: vec![found.clone()],
                evaluated: [String::from("a")].into_iter().collect(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert_eq!(changed.opened.len(), 1);

        let stored: Coverage = store
            .kv_get("insights.coverage")
            .unwrap()
            .expect("the coverage is there the moment the findings are");
        assert_eq!(stored.scanned_at, 1_000);
        assert_eq!(get(&store, &found.id).unwrap().state, State::Open);
    }

    #[test]
    fn a_finding_keeps_its_identity_and_resolves_after_two_clean_scans() {
        let store = store();
        let found = insight("duplex_mismatch", "a", "Gi0/1", Severity::High);
        let evaluated: BTreeSet<String> = [String::from("a")].into_iter().collect();

        let first = reconcile(
            &store,
            1_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: vec![found.clone()],
                evaluated: evaluated.clone(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert_eq!(first.opened.len(), 1);
        assert_eq!(first.open.len(), 1);
        let id = found.id.clone();
        assert_eq!(get(&store, &id).unwrap().first_seen, 1_000);

        // Seen again: same id, same first_seen, new last_seen, nothing opened.
        let again = reconcile(
            &store,
            2_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: vec![found.clone()],
                evaluated: evaluated.clone(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert!(again.opened.is_empty() && again.resolved.is_empty());
        let stored = get(&store, &id).unwrap();
        assert_eq!((stored.first_seen, stored.last_seen), (1_000, 2_000));
        assert_eq!(stored.occurrences, 1);

        // Gone once: still open, because one clean scan is not two.
        let clean = Outcome {
            check: "duplex_mismatch",
            found: Vec::new(),
            evaluated: evaluated.clone(),
            ..Outcome::default()
        };
        let first_clean = reconcile(&store, 3_000, &[clean]).unwrap();
        assert!(first_clean.resolved.is_empty());
        assert_eq!(get(&store, &id).unwrap().state, State::Open);

        let second_clean = reconcile(
            &store,
            4_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: Vec::new(),
                evaluated: evaluated.clone(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert_eq!(second_clean.resolved.len(), 1);
        let stored = get(&store, &id).unwrap();
        assert_eq!(stored.state, State::Resolved);
        assert_eq!(stored.resolved_at, Some(4_000));
        assert_eq!(stored.ended.as_deref(), Some(NOT_FOUND_AGAIN));

        // Back again: the same insight, counted as a second occurrence.
        let returned = reconcile(
            &store,
            5_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: vec![found.clone()],
                evaluated: evaluated.clone(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert_eq!(returned.opened.len(), 1);
        let stored = get(&store, &id).unwrap();
        assert_eq!(
            (stored.state, stored.occurrences, stored.first_seen),
            (State::Open, 2, 1_000)
        );
        assert_eq!(stored.ended, None, "it is not over any more");
    }

    #[test]
    fn a_device_that_was_not_evaluated_never_resolves_its_own_findings() {
        let store = store();
        let found = insight("duplex_mismatch", "a", "Gi0/1", Severity::High);
        reconcile(
            &store,
            1_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: vec![found.clone()],
                evaluated: [String::from("a")].into_iter().collect(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        for at in [2_000, 3_000, 4_000] {
            // The scan could not decide for `a` (no data), so the finding stands.
            reconcile(
                &store,
                at,
                &[Outcome {
                    check: "duplex_mismatch",
                    found: Vec::new(),
                    evaluated: BTreeSet::new(),
                    ..Outcome::default()
                }],
            )
            .unwrap();
        }
        assert_eq!(get(&store, &found.id).unwrap().state, State::Open);
    }

    #[test]
    fn a_finding_whose_subject_could_not_be_judged_is_neither_seen_again_nor_counted_clean() {
        let store = store();
        let found = insight(
            "qos_class_dropping",
            "a",
            "Gi0/0 out WAN/BULK",
            Severity::Medium,
        );
        let evaluated: BTreeSet<String> = [String::from("a")].into_iter().collect();
        let scan = |at: i64, seen: bool, undecided: bool| {
            reconcile(
                &store,
                at,
                &[Outcome {
                    check: "qos_class_dropping",
                    found: if seen {
                        vec![found.clone()]
                    } else {
                        Vec::new()
                    },
                    evaluated: evaluated.clone(),
                    undecided: if undecided {
                        [found.id.clone()].into_iter().collect()
                    } else {
                        BTreeSet::new()
                    },
                    ..Outcome::default()
                }],
            )
            .unwrap()
        };
        scan(1_000, true, false);
        // The device was decided for (another class of it was judged), and
        // this one could not be, three scans running.
        for at in [2_000, 3_000, 4_000] {
            let changed = scan(at, false, true);
            assert!(changed.resolved.is_empty() && changed.opened.is_empty());
        }
        let held = get(&store, &found.id).unwrap();
        assert_eq!(
            (held.state, held.last_seen, held.occurrences),
            (State::Open, 1_000, 1),
            "not seen again either: last_seen is when it was"
        );

        // Judged again and gone, twice: resolved, as any finding is.
        scan(5_000, false, false);
        assert_eq!(scan(6_000, false, false).resolved.len(), 1);
    }

    #[test]
    fn a_dismissal_holds_until_it_expires() {
        let store = store();
        let found = insight("telnet_enabled", "a", "line vty", Severity::High);
        let evaluated: BTreeSet<String> = [String::from("a")].into_iter().collect();
        reconcile(
            &store,
            1_000,
            &[Outcome {
                check: "telnet_enabled",
                found: vec![found.clone()],
                evaluated: evaluated.clone(),
                ..Outcome::default()
            }],
        )
        .unwrap();

        let mut dismissed = get(&store, &found.id).unwrap();
        dismissed.state = State::Dismissed;
        dismissed.dismissed_until = Some(5_000);
        save(&store, &dismissed).unwrap();

        // Still there, still dismissed, and not reported as newly opened.
        let during = reconcile(
            &store,
            2_000,
            &[Outcome {
                check: "telnet_enabled",
                found: vec![found.clone()],
                evaluated: evaluated.clone(),
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert!(during.opened.is_empty());
        assert!(during.open.is_empty(), "a dismissed finding is not open");
        assert_eq!(get(&store, &found.id).unwrap().state, State::Dismissed);

        // After it expires the next sighting opens it again.
        let after = reconcile(
            &store,
            6_000,
            &[Outcome {
                check: "telnet_enabled",
                found: vec![found.clone()],
                evaluated,
                ..Outcome::default()
            }],
        )
        .unwrap();
        assert_eq!(after.opened.len(), 1);
        assert_eq!(get(&store, &found.id).unwrap().state, State::Open);
    }

    #[test]
    fn lists_filter_count_and_page_in_sql() {
        let store = store();
        let mut findings = Vec::new();
        for (index, severity) in [
            Severity::Critical,
            Severity::High,
            Severity::Medium,
            Severity::Low,
            Severity::Info,
        ]
        .into_iter()
        .enumerate()
        {
            let mut insight = insight("duplex_mismatch", "a", &format!("Gi0/{index}"), severity);
            insight.related.push(Related {
                device_id: "b".into(),
                subject: "Gi1/0/1".into(),
                device: "SW2".into(),
            });
            findings.push(insight);
        }
        let mut lab = insight("unused_vlan", "c", "VLAN 40", Severity::Info);
        lab.lab = true;
        lab.category = Category::Hygiene;
        findings.push(lab);
        reconcile(
            &store,
            1_000,
            &[Outcome {
                check: "duplex_mismatch",
                found: findings.clone(),
                evaluated: BTreeSet::new(),
                ..Outcome::default()
            }],
        )
        .unwrap();

        let open = Filter {
            state: Some("open".into()),
            include_lab: true,
            ..Filter::default()
        };
        let (page_one, cursor) = page(&store, &open, None, 2).unwrap();
        assert_eq!(page_one.len(), 2);
        assert_eq!(page_one[0].severity, Severity::Critical);
        let (page_two, _) = page(&store, &open, cursor.as_deref(), 10).unwrap();
        assert_eq!(page_two.len(), 4);
        assert!(
            page_two
                .iter()
                .all(|insight| insight.severity < Severity::High)
        );

        // Lab devices are excluded unless asked for.
        let (without_lab, _) = page(
            &store,
            &Filter {
                state: Some("open".into()),
                ..Filter::default()
            },
            None,
            10,
        )
        .unwrap();
        assert_eq!(without_lab.len(), 5);

        // The far end of a link finds the finding too.
        let (far, _) = page(
            &store,
            &Filter {
                device_id: Some("b".into()),
                include_lab: true,
                ..Filter::default()
            },
            None,
            10,
        )
        .unwrap();
        assert_eq!(far.len(), 5);

        let (severity, category) = counts(
            &store,
            &Filter {
                include_lab: true,
                ..Filter::default()
            },
        )
        .unwrap();
        assert_eq!(severity["critical"], 1);
        assert_eq!(severity["info"], 2);
        assert_eq!(category["physical"], 5);
        assert_eq!(category["hygiene"], 1);

        // Free text searches the device, subject, title and check.
        let (hits, _) = page(
            &store,
            &Filter {
                query: Some("gi0/3".into()),
                include_lab: true,
                ..Filter::default()
            },
            None,
            10,
        )
        .unwrap();
        assert_eq!(hits.len(), 1);

        forget_device(&store, "a", 2_000).unwrap();
        assert_eq!(
            page(
                &store,
                &Filter {
                    include_lab: true,
                    ..Filter::default()
                },
                None,
                10
            )
            .unwrap()
            .0
            .len(),
            1
        );
        assert_eq!(get(&store, "nope").unwrap_err().code, "not_found");
        assert_eq!(
            page(&store, &Filter::default(), Some("rubbish"), 10)
                .unwrap_err()
                .code,
            "invalid"
        );
    }

    /// What one scan says about the finding of `a`, and what becomes of it.
    fn after(outcome: impl Fn(&str) -> Outcome, scans: usize) -> Insight {
        let store = store();
        let found = insight("down_uplink", "a", "Gi0/1", Severity::High);
        let opened = Outcome {
            check: "down_uplink",
            found: vec![found.clone()],
            evaluated: set(&["a"]),
            ..Outcome::default()
        };
        reconcile(&store, 1_000, &[opened]).unwrap();
        for scan in 0..scans {
            let outcome = Outcome {
                check: "down_uplink",
                ..outcome(&found.id)
            };
            reconcile(&store, 2_000 + scan as i64, &[outcome]).unwrap();
        }
        get(&store, &found.id).unwrap()
    }

    #[test]
    fn a_finding_about_something_that_is_gone_ends_at_once_and_says_so() {
        let over = after(
            |id| Outcome {
                over: [(id.to_string(), "Gi0/1 is gone".to_string())].into(),
                // Also where nothing else could be judged.
                skipped: [("a".to_string(), "no data")].into(),
                ..Outcome::default()
            },
            1,
        );
        assert_eq!(over.state, State::Resolved);
        assert_eq!(over.ended.as_deref(), Some("Gi0/1 is gone"));
    }

    #[test]
    fn a_finding_that_still_stands_is_seen_again_though_it_was_not_found_anew() {
        let standing = after(
            |id| Outcome {
                standing: set(&[id]),
                evaluated: set(&["a"]),
                ..Outcome::default()
            },
            5,
        );
        assert_eq!((standing.state, standing.last_seen), (State::Open, 2_004));
    }

    /// Reopened by hand on the eighth day, it has a week again: the next scan
    /// that cannot judge it must not undo what somebody has just decided.
    #[test]
    fn a_finding_that_is_opened_again_is_given_its_week_again() {
        let store = store();
        let found = insight("down_uplink", "a", "Gi0/1", Severity::High);
        let id = found.id.clone();
        let scan = |at: i64, found: Vec<Insight>| {
            let outcome = Outcome {
                check: "down_uplink",
                found,
                undecided: set(&[&id]),
                ..Outcome::default()
            };
            reconcile(&store, at, &[outcome]).unwrap();
            get(&store, &id).unwrap()
        };
        let day = 86_400_000;
        scan(0, vec![found]);
        let mut dismissed = scan(day, Vec::new());
        dismissed.state = State::Dismissed;
        save(&store, &dismissed).unwrap();
        for at in 2..=9 {
            assert_eq!(scan(at * day, Vec::new()).state, State::Dismissed);
        }
        let mut reopened = dismissed;
        reopened.state = State::Open;
        save(&store, &reopened).unwrap();
        for at in 9..=15 {
            assert_eq!(scan(at * day + 1, Vec::new()).state, State::Open, "{at}");
        }
        assert_eq!(scan(16 * day + 1, Vec::new()).state, State::Resolved);
    }

    /// What the next scan is told about a port that was missing: since which
    /// reading, until a reading has it again or nobody can say.
    #[test]
    fn a_thing_that_is_missing_is_remembered_until_it_is_seen_again() {
        let store = store();
        let found = insight("down_uplink", "a", "Gi0/1", Severity::High);
        let scan = |at: i64, outcome: Outcome| {
            let outcome = Outcome {
                check: "down_uplink",
                evaluated: set(&["a"]),
                ..outcome
            };
            reconcile(&store, at, &[outcome]).unwrap();
            let holds = held(&store).unwrap();
            holds
                .values()
                .flatten()
                .next()
                .expect("it is open all the time")
                .missing_at
        };
        let missing = |since: i64| Outcome {
            missing: [(found.id.clone(), since)].into(),
            ..Outcome::default()
        };
        let seen = || Outcome {
            found: vec![found.clone()],
            ..Outcome::default()
        };
        assert_eq!(scan(1_000, seen()), None);
        // However often the one reading is looked at: it is not a clean scan.
        for at in [2_000, 3_000, 4_000] {
            assert_eq!(scan(at, missing(1_900)), Some(1_900));
        }
        let undecided = Outcome {
            undecided: set(&[&found.id]),
            ..Outcome::default()
        };
        assert_eq!(scan(5_000, undecided), None, "there, and not to be judged");
        assert_eq!(scan(6_000, missing(5_900)), Some(5_900));
        assert_eq!(scan(7_000, seen()), None);
    }

    /// An uplink that is still down when its dismissal runs out: nothing
    /// finds it anew, and it must come back all the same.
    #[test]
    fn a_dismissal_runs_out_for_a_finding_that_only_stands_too() {
        let store = store();
        let found = insight("down_uplink", "a", "Gi0/1", Severity::High);
        let opened = Outcome {
            check: "down_uplink",
            found: vec![found.clone()],
            evaluated: set(&["a"]),
            ..Outcome::default()
        };
        reconcile(&store, 1_000, &[opened]).unwrap();
        let mut dismissed = get(&store, &found.id).unwrap();
        dismissed.state = State::Dismissed;
        dismissed.dismissed_until = Some(5_000);
        dismissed.dismiss_note = Some("the contractor is on it".into());
        save(&store, &dismissed).unwrap();

        let stands = |at: i64| {
            let outcome = Outcome {
                check: "down_uplink",
                standing: set(&[&found.id]),
                evaluated: set(&["a"]),
                ..Outcome::default()
            };
            reconcile(&store, at, &[outcome]).unwrap()
        };
        assert!(stands(4_999).opened.is_empty());
        assert_eq!(get(&store, &found.id).unwrap().state, State::Dismissed);
        assert_eq!(stands(5_000).opened.len(), 1);
        let back = get(&store, &found.id).unwrap();
        assert_eq!((back.state, back.occurrences), (State::Open, 2));
        assert_eq!((back.dismissed_until, back.dismiss_note), (None, None));
        assert!(stands(6_000).opened.is_empty(), "once");
    }

    #[test]
    fn a_device_with_nothing_of_the_kind_left_has_no_finding_about_it() {
        let nothing = |_: &str| Outcome {
            skipped: [("a".to_string(), "no port with a neighbour")].into(),
            nothing: [("a".to_string(), "no port with a neighbour")].into(),
            ..Outcome::default()
        };
        assert_eq!(after(nothing, 1).state, State::Open, "one scan is not two");
        let ended = after(nothing, 2);
        assert_eq!(ended.state, State::Resolved);
        assert_eq!(ended.ended.as_deref(), Some("no port with a neighbour"));
    }

    #[test]
    fn a_finding_nobody_can_judge_is_not_kept_for_ever() {
        let day = 86_400_000;
        let store = store();
        let found = insight("high_cpu", "a", "CPU", Severity::Medium);
        let dismissed = insight("high_cpu", "a", "CPU 2", Severity::Medium);
        let outcome = |seen: bool| Outcome {
            check: "high_cpu",
            found: if seen {
                vec![found.clone(), dismissed.clone()]
            } else {
                Vec::new()
            },
            skipped: [("a".to_string(), "no samples")].into(),
            ..Outcome::default()
        };
        reconcile(&store, day, &[outcome(true)]).unwrap();
        let mut decided = get(&store, &dismissed.id).unwrap();
        decided.state = State::Dismissed;
        save(&store, &decided).unwrap();

        // Unjudged for six days, then judged once, and the days count anew.
        for now in 2..=8 {
            reconcile(&store, now * day, &[outcome(false)]).unwrap();
        }
        assert_eq!(get(&store, &found.id).unwrap().state, State::Open);
        reconcile(&store, 9 * day, &[outcome(true)]).unwrap();
        for now in 10..=16 {
            reconcile(&store, now * day, &[outcome(false)]).unwrap();
        }
        assert_eq!(get(&store, &found.id).unwrap().state, State::Open);

        let changed = reconcile(&store, 17 * day, &[outcome(false)]).unwrap();
        assert_eq!(changed.resolved.len(), 1);
        let ended = get(&store, &found.id).unwrap();
        assert_eq!(ended.state, State::Resolved);
        let why = ended.ended.unwrap();
        assert!(
            why.contains("no scan since 1970-01-11 00:00 UTC") && why.contains("(no samples)"),
            "since when, and why: {why}"
        );
        assert_eq!(
            get(&store, &dismissed.id).unwrap().state,
            State::Dismissed,
            "what somebody decided is not undone by a device that does not answer"
        );
    }

    /// Nocturne was closed over the holidays. The first scan afterwards comes
    /// before the device was read again, and may not take the fortnight in
    /// which nobody looked for one in which nobody could tell.
    #[test]
    fn a_week_in_which_nocturne_was_closed_ends_no_finding() {
        let (day, store) = (86_400_000, store());
        let found = insight("high_cpu", "a", "CPU", Severity::High);
        let outcome = |found: Vec<Insight>| Outcome {
            check: "high_cpu",
            found,
            skipped: [("a".to_string(), "no samples")].into(),
            ..Outcome::default()
        };
        reconcile(&store, day, &[outcome(vec![found.clone()])]).unwrap();
        reconcile(&store, 2 * day, &[outcome(Vec::new())]).unwrap();
        // Of the eighteen days until the next scan one counts, and every day
        // after that: on day 25 it has been six, and on day 26 a week.
        for now in 20..=25 {
            reconcile(&store, now * day, &[outcome(Vec::new())]).unwrap();
            assert_eq!(get(&store, &found.id).unwrap().state, State::Open, "{now}");
        }
        reconcile(&store, 26 * day, &[outcome(Vec::new())]).unwrap();
        assert_eq!(get(&store, &found.id).unwrap().state, State::Resolved);
    }

    #[test]
    fn a_scan_of_one_device_says_nothing_about_the_findings_of_another() {
        let store = store();
        let near = insight("duplex_mismatch", "a", "Gi0/1", Severity::High);
        let far = insight("duplex_mismatch", "b", "Gi0/1", Severity::High);
        let linked = insight("duplex_mismatch", "b", "Gi0/2", Severity::High);
        let both = Outcome {
            check: "duplex_mismatch",
            found: vec![near.clone(), far.clone(), linked.clone()],
            evaluated: set(&["a", "b"]),
            ..Outcome::default()
        };
        scan_of(&store, 1_000, &["a", "b"], &[both]);
        // Two scans of `a`, which judge the link it has to `b` and so decide
        // for `b` too, but not for the other port over there.
        for at in [2_000, 3_000] {
            let outcome = Outcome {
                check: "duplex_mismatch",
                evaluated: set(&["a", "b"]),
                judged: set(&[&near.id, &linked.id]),
                ..Outcome::default()
            };
            scan_of(&store, at, &["a"], &[outcome]);
        }
        let state = |insight: &Insight| get(&store, &insight.id).unwrap().state;
        assert_eq!(state(&near), State::Resolved);
        assert_eq!(state(&linked), State::Resolved);
        assert_eq!(state(&far), State::Open);
    }

    #[test]
    fn what_a_check_said_about_a_device_stands_until_it_is_asked_again() {
        let store = store();
        let outcome = |evaluated: &[&str], skipped: &[(&str, &'static str)]| Outcome {
            check: "high_cpu",
            evaluated: set(evaluated),
            skipped: skipped
                .iter()
                .map(|(id, reason)| (id.to_string(), *reason))
                .collect(),
            ..Outcome::default()
        };
        let all = outcome(&["a", "b"], &[("c", "no samples")]);
        scan_of(&store, 1_000, &["a", "b", "c"], &[all]);
        let (_, examined) = scan_of(&store, 2_000, &["a"], &[outcome(&[], &[("a", "stopped")])]);
        let row = &examined.checks["high_cpu"];
        assert_eq!((row.evaluated, row.oldest, row.newest), (1, 1_000, 2_000));
        let mut reasons = row.reasons.clone();
        reasons.sort();
        assert_eq!(
            reasons,
            [("no samples".to_string(), 1), ("stopped".to_string(), 1)]
        );

        // A device that is not there any more leaves it, and so does a check
        // that was switched off.
        let without_c = |void: &[&'static str]| {
            let mut seen = Examined::default();
            super::reconcile(
                &store,
                &Scan {
                    now: 3_000,
                    targets: &set(&["a"]),
                    known: &set(&["a", "b"]),
                    read_at: &ReadAt::new(),
                    outcomes: &[],
                    void,
                },
                |examined| {
                    seen = examined.clone();
                    coverage_at(3_000)
                },
            )
            .unwrap();
            seen
        };
        let row = &without_c(&[]).checks["high_cpu"];
        assert_eq!((row.evaluated, row.reasons.len()), (1, 1));
        assert!(without_c(&["high_cpu"]).checks.is_empty());
    }

    #[test]
    fn a_device_that_left_takes_its_findings_and_ends_those_it_shared() {
        let store = store();
        let shared = |id: &str, subject: &str, others: &[(&str, &str)]| {
            let mut insight = insight("duplex_mismatch", id, subject, Severity::High);
            insight.related = others
                .iter()
                .map(|(device_id, device)| Related {
                    device_id: device_id.to_string(),
                    device: device.to_string(),
                    subject: "Gi0/2".into(),
                })
                .collect();
            insight
        };
        let own = shared("b", "Gi0/9", &[]);
        let pair = shared("a", "Gi0/1", &[("b", "SW2")]);
        let three = shared("a", "Gi0/2", &[("b", "SW2"), ("c", "SW3")]);
        let decided = shared("a", "Gi0/3", &[("b", "SW2")]);
        let outcome = Outcome {
            check: "duplex_mismatch",
            found: vec![own.clone(), pair.clone(), three.clone(), decided.clone()],
            evaluated: set(&["a", "b"]),
            ..Outcome::default()
        };
        scan_of(&store, 1_000, &["a", "b"], &[outcome]);
        let mut dismissed = get(&store, &decided.id).unwrap();
        dismissed.state = State::Dismissed;
        save(&store, &dismissed).unwrap();
        assert_eq!(
            owners_of_shared(&store, &["b".to_string()]).unwrap(),
            ["a"],
            "new data about `b` can end a finding `a` owns"
        );

        assert_eq!(forget_device(&store, "b", 2_000).unwrap(), ["a"]);
        assert_eq!(get(&store, &own.id).unwrap_err().code, "not_found");
        let ended = get(&store, &pair.id).unwrap();
        assert_eq!(ended.state, State::Resolved);
        assert_eq!(
            ended.ended.as_deref(),
            Some("SW2 is not in the inventory any more")
        );
        let left = get(&store, &three.id).unwrap();
        assert_eq!((left.state, left.related.len()), (State::Open, 1));
        assert_eq!(get(&store, &decided.id).unwrap().state, State::Dismissed);

        // The event that says so can be missed; the next scan looks.
        forget_missing(&store, &set(&["a"]), 3_000).unwrap();
        assert_eq!(
            get(&store, &three.id).unwrap().ended.as_deref(),
            Some("SW3 is not in the inventory any more")
        );
    }

    #[test]
    fn one_that_is_opened_again_by_hand_has_two_scans_before_it() {
        let store = store();
        let found = insight("duplex_mismatch", "a", "Gi0/1", Severity::High);
        let outcome = |seen: bool| Outcome {
            check: "duplex_mismatch",
            found: if seen {
                vec![found.clone()]
            } else {
                Vec::new()
            },
            evaluated: set(&["a"]),
            ..Outcome::default()
        };
        reconcile(&store, 1_000, &[outcome(true)]).unwrap();
        reconcile(&store, 2_000, &[outcome(false)]).unwrap();
        reconcile(&store, 3_000, &[outcome(false)]).unwrap();
        let mut insight = get(&store, &found.id).unwrap();
        assert_eq!(insight.state, State::Resolved);
        insight.state = State::Open;
        save(&store, &insight).unwrap();
        reconcile(&store, 4_000, &[outcome(false)]).unwrap();
        assert_eq!(get(&store, &found.id).unwrap().state, State::Open);
    }

    /// One scan of `a` and `b` that looks for what is wrong with a cable
    /// between them, given when the interfaces of each were read.
    fn looked(store: &Store, now: i64, read: [i64; 2], outcome: Outcome) -> Vec<String> {
        let read_at: ReadAt = ["a", "b"]
            .into_iter()
            .zip(read)
            .map(|(device_id, at)| (device_id.to_string(), [(Source::Interfaces, at)].into()))
            .collect();
        let outcome = Outcome {
            check: "duplex_mismatch",
            evaluated: set(&["a", "b"]),
            ..outcome
        };
        let (changed, _) = super::reconcile(
            store,
            &Scan {
                now,
                targets: &set(&["a", "b"]),
                known: &set(&["a", "b"]),
                read_at: &read_at,
                outcomes: &[outcome],
                void: &[],
            },
            |_| coverage_at(now),
        )
        .unwrap();
        changed
            .resolved
            .into_iter()
            .map(|insight| insight.ended.expect("why it is over"))
            .collect()
    }

    fn cable() -> Insight {
        let mut found = insight("duplex_mismatch", "a", "Gi0/1", Severity::High);
        found.related.push(Related {
            device_id: "b".into(),
            subject: "Gi0/2".into(),
            device: "SW2".into(),
        });
        found
    }

    #[test]
    fn a_finding_ends_with_the_second_reading_without_it_and_not_with_the_second_scan() {
        let store = store();
        let found = cable();
        let seen = || Outcome {
            found: vec![found.clone()],
            ..Outcome::default()
        };
        let none = Outcome::default;
        let waits = || get(&store, &found.id).unwrap().not_found_at;
        looked(&store, 1_000, [900, 950], seen());
        // However often the same data is scanned.
        for now in [2_000, 3_000, 4_000] {
            assert!(looked(&store, now, [1_900, 1_950], none()).is_empty());
            assert_eq!(waits(), Some(1_900), "as of the older of the two");
        }
        // The near end was read again, and the far end is what it was.
        assert!(looked(&store, 5_000, [4_900, 1_950], none()).is_empty());
        assert!(looked(&store, 6_000, [5_900, 1_950], none()).is_empty());
        assert_eq!(
            looked(&store, 7_000, [5_900, 6_950], none()),
            ["two readings in a row did not show it any more"]
        );
        assert_eq!(waits(), None);

        // It is back, and what was read before that counts for nothing.
        looked(&store, 8_000, [7_900, 7_900], seen());
        assert!(looked(&store, 9_000, [8_900, 8_900], none()).is_empty());
        looked(&store, 10_000, [9_900, 9_900], seen());
        assert_eq!(waits(), None);
        assert!(looked(&store, 11_000, [10_900, 10_900], none()).is_empty());
        assert_eq!(
            looked(&store, 12_000, [11_900, 11_900], none()).len(),
            1,
            "and now it is over"
        );
    }

    #[test]
    fn a_line_in_the_log_ends_a_finding_without_another_reading() {
        let store = store();
        let found = cable();
        let proven = || Outcome {
            judged: set(&[&found.id]),
            proven: set(&[&found.id]),
            ..Outcome::default()
        };
        let seen = Outcome {
            found: vec![found.clone()],
            ..Outcome::default()
        };
        looked(&store, 1_000, [900, 900], seen);
        assert!(looked(&store, 2_000, [900, 900], proven()).is_empty());
        assert_eq!(
            looked(&store, 3_000, [900, 900], proven()),
            ["two scans in a row looked and did not find it any more"]
        );
    }

    #[test]
    fn one_that_is_gone_from_a_device_nobody_reads_any_more_ends_after_a_week() {
        let store = store();
        let found = cable();
        let seen = Outcome {
            found: vec![found.clone()],
            ..Outcome::default()
        };
        let day = 86_400_000;
        looked(&store, day, [day, day], seen);
        for now in 2..=9 {
            assert!(looked(&store, now * day, [2 * day, 2 * day], Outcome::default()).is_empty());
        }
        let ended = looked(&store, 10 * day, [2 * day, 2 * day], Outcome::default());
        assert!(
            ended[0].contains("the last reading did not show it"),
            "{ended:?}"
        );
    }

    /// The version before counted scans and did not write down what of.
    #[test]
    fn a_clean_scan_counted_before_an_update_is_not_the_first_of_two_readings() {
        let store = store();
        let found = cable();
        store.with(|conn| write(conn, &found, 1)).unwrap();
        assert!(looked(&store, 2_000, [1_900, 1_900], Outcome::default()).is_empty());
        assert!(looked(&store, 3_000, [1_900, 1_900], Outcome::default()).is_empty());
        assert_eq!(
            looked(&store, 4_000, [3_900, 3_900], Outcome::default()).len(),
            1
        );
    }

    #[test]
    fn one_that_is_opened_again_by_hand_has_two_readings_before_it() {
        let store = store();
        let found = cable();
        let seen = Outcome {
            found: vec![found.clone()],
            ..Outcome::default()
        };
        looked(&store, 1_000, [900, 900], seen);
        looked(&store, 2_000, [1_900, 1_900], Outcome::default());
        let mut reopened = get(&store, &found.id).unwrap();
        reopened.not_found_at = None;
        save(&store, &reopened).unwrap();
        assert!(looked(&store, 3_000, [2_900, 2_900], Outcome::default()).is_empty());
        assert_eq!(get(&store, &found.id).unwrap().not_found_at, Some(2_900));
    }
}
