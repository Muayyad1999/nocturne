//! Who had an address, from when until when.
//!
//! An ARP table says who has an address *now*, and the next table overwrites
//! it. [`crate::db`] keeps that newest sighting; this file keeps what was
//! there before. One row is one **stay**: a MAC on an address, as one router's
//! table showed it, from the first reading that had it to the last.
//!
//! Three things decide the shape of it.
//!
//! * **Only what changes is written.** An entry that is still in the newest
//!   table has no `last_seen` of its own: it was in every reading up to the
//!   router's newest one, and that time stands once, with the reading. A table
//!   of five thousand hosts read every five minutes costs nothing here until
//!   somebody comes or goes.
//! * **A time without readings is not a time without hosts.** The readings of
//!   each router are kept as runs ([`Look`]), so "nobody had it then" and
//!   "nobody was looking then" are different answers.
//! * **An older version kept less.** It had one "first seen" for an address,
//!   whoever held it. That time belongs to nobody in particular, and
//!   [`init`] carries it over as exactly that.

use std::collections::{BTreeMap, HashMap, HashSet};

use nocturne_app::AppResult;
use nocturne_app::store::Store;
use rusqlite::{Connection, OptionalExtension, Row, ToSql, params};

use crate::model::{Observation, ObservationKind};
use crate::net::{self, Addr, Net};
use crate::{collected, db};

pub const MINUTE_MS: i64 = 60_000;
pub const HOUR_MS: i64 = 60 * MINUTE_MS;
pub const DAY_MS: i64 = 24 * HOUR_MS;

/// How long an ARP table remembers somebody who no longer answers: four hours
/// on the platforms that remember longest (`arp timeout 14400`).
///
/// It decides two things. Readings no further apart than this are one unbroken
/// look, because the later table still speaks for the time between them. And
/// an entry that was gone for less than this, with nobody else in between, was
/// never away: a phone that sleeps through one reading is not two guests.
pub const REMEMBERED_MS: i64 = 4 * HOUR_MS;

const SCHEMA: &str = "
-- Where a stay was seen: one interface of one device, in one of its tables.
-- Kept apart so that a stay is a few numbers and not the names again.
CREATE TABLE IF NOT EXISTS ipam_watch (
    id        INTEGER PRIMARY KEY,
    -- '' for production, 'lab:<lab id>' for a lab.
    scope     TEXT NOT NULL,
    -- 'arp', 'interface', or 'before': what a version that did not keep the
    -- holders knew about an address.
    kind      TEXT NOT NULL,
    device_id TEXT NOT NULL,
    -- The last name it was known by.
    device    TEXT NOT NULL,
    interface TEXT NOT NULL,
    UNIQUE (device_id, kind, interface)
);
CREATE TABLE IF NOT EXISTS ipam_holder (
    id         INTEGER PRIMARY KEY,
    watch      INTEGER NOT NULL,
    family     INTEGER NOT NULL,
    ip_key     TEXT NOT NULL,
    -- Twelve hex digits; '' when it is not known.
    mac        TEXT NOT NULL,
    first_seen INTEGER NOT NULL,
    -- NULL while it is in the newest table: the time is that table's.
    last_seen  INTEGER,
    -- The first reading that no longer showed it; NULL with a last_seen when
    -- nobody has looked since.
    until      INTEGER,
    -- The reading before the first one, which did not show it yet; NULL when
    -- there was none. Between the two nobody knows who had the address.
    absent_at  INTEGER
);
CREATE INDEX IF NOT EXISTS ipam_holder_address ON ipam_holder (family, ip_key, last_seen);
CREATE INDEX IF NOT EXISTS ipam_holder_mac ON ipam_holder (mac);
CREATE INDEX IF NOT EXISTS ipam_holder_age ON ipam_holder (last_seen) WHERE last_seen IS NOT NULL;
CREATE INDEX IF NOT EXISTS ipam_holder_open ON ipam_holder (watch) WHERE last_seen IS NULL;
CREATE INDEX IF NOT EXISTS ipam_holder_private ON ipam_holder (last_seen)
    WHERE last_seen IS NOT NULL AND substr(mac, 2, 1) IN ('2', '6', 'a', 'e');

-- When a device's table was read, as runs of readings close enough together to
-- speak for the time between them.
CREATE TABLE IF NOT EXISTS ipam_look (
    id        INTEGER PRIMARY KEY,
    scope     TEXT NOT NULL,
    kind      TEXT NOT NULL,
    device_id TEXT NOT NULL,
    device    TEXT NOT NULL,
    from_at   INTEGER NOT NULL,
    to_at     INTEGER NOT NULL,
    readings  INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS ipam_look_device ON ipam_look (device_id, kind, to_at);
CREATE INDEX IF NOT EXISTS ipam_look_newest ON ipam_look (to_at);

-- The newest table of a device that was read while the clock was wrong. When
-- that was nobody knows; `counts_as` is a time it was certainly not before.
CREATE TABLE IF NOT EXISTS ipam_untimed (
    device_id TEXT NOT NULL,
    kind      TEXT NOT NULL,
    at        INTEGER NOT NULL,
    counts_as INTEGER NOT NULL,
    PRIMARY KEY (device_id, kind)
) WITHOUT ROWID;

-- What was there before times were moved, for as long as that can be undone.
CREATE TABLE IF NOT EXISTS ipam_holder_undo AS SELECT * FROM ipam_holder WHERE 0;
CREATE TABLE IF NOT EXISTS ipam_look_undo AS SELECT * FROM ipam_look WHERE 0;
CREATE TABLE IF NOT EXISTS ipam_observation_undo (scope TEXT NOT NULL, body TEXT NOT NULL);
";

/// The tables, and once in the life of a database what an older version kept.
pub fn init(store: &Store) -> AppResult<()> {
    let kept_before = store.with(|conn| {
        conn.query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'ipam_holder'",
            [],
            |_| Ok(()),
        )
        .optional()
    })?;
    store.transaction(|tx| {
        tx.execute_batch(SCHEMA)?;
        if kept_before.is_none() {
            carry_over(tx)?;
        }
        Ok(())
    })
}

/// Take over the sightings of a version that kept one row an address and
/// router, whoever held it.
///
/// Nothing is lost: every sighting becomes a stay. Nothing is invented: the
/// only reading known to have shown *this* MAC is the one the row comes from,
/// so that is where its stay begins. The older "first seen" was the address's
/// and not the holder's; it is kept as such, with no MAC, and the sighting
/// stops claiming it.
fn carry_over(tx: &Connection) -> rusqlite::Result<()> {
    let sightings: Vec<Observation> = {
        let mut statement =
            tx.prepare("SELECT body FROM ipam_observation ORDER BY device_id, kind, ip_key")?;
        let rows = statement.query_map([], db::observation_of)?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    // The newest reading of each table: what is not in it had left by then.
    let mut newest: BTreeMap<(String, ObservationKind), i64> = BTreeMap::new();
    for sighting in &sightings {
        let at = newest
            .entry((sighting.device_id.clone(), sighting.kind))
            .or_insert(sighting.collected_at);
        *at = (*at).max(sighting.collected_at);
    }
    let mut looked: HashSet<(String, ObservationKind)> = HashSet::new();
    for mut sighting in sightings {
        let Ok(address) = net::addr(&sighting.ip) else {
            continue;
        };
        let seen_from = Reader::of(&sighting);
        let read_at = newest[&(sighting.device_id.clone(), sighting.kind)];
        if looked.insert((sighting.device_id.clone(), sighting.kind)) {
            note_look(tx, &seen_from, sighting.kind.as_str(), read_at)?;
        }
        // That version took an entry nobody had answered on for a holder, and
        // showed its address as one in use.
        if sighting.kind == ObservationKind::Arp
            && collected::mac_that_answered(&address, sighting.mac.as_deref().unwrap_or_default())
                .is_none()
        {
            tx.execute(
                "DELETE FROM ipam_observation WHERE device_id = ?1 AND kind = ?2 AND ip_key = ?3",
                params![sighting.device_id, sighting.kind.as_str(), address.key()],
            )?;
            continue;
        }
        let mac = bare(sighting.mac.as_deref());
        let watch = watch_id(tx, &seen_from, sighting.kind.as_str(), &sighting.interface)?;
        match sighting.kind {
            // Whoever's hardware it was, the address was this device's on this
            // interface: the time is the holder's own.
            ObservationKind::Interface => {
                insert(tx, watch, &address, &mac, sighting.first_seen, None, None)?;
            }
            ObservationKind::Arp => {
                let gone = !sighting.current;
                insert(
                    tx,
                    watch,
                    &address,
                    &mac,
                    sighting.last_seen,
                    gone.then_some(sighting.last_seen),
                    (gone && read_at > sighting.last_seen).then_some(read_at),
                )?;
                if sighting.first_seen < sighting.last_seen {
                    let before = watch_id(tx, &seen_from, BEFORE, &sighting.interface)?;
                    insert(
                        tx,
                        before,
                        &address,
                        "",
                        sighting.first_seen,
                        Some(sighting.last_seen),
                        None,
                    )?;
                    sighting.first_seen = sighting.last_seen;
                    db::write_observation(tx, &sighting)?;
                }
            }
        }
    }
    Ok(())
}

/// The kind of a stay an older version left behind: an address in use, by
/// nobody it could name.
const BEFORE: &str = "before";

// ------------------------------------------------------------------ writing

/// The device a table was read from.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    pub device_id: &'a str,
    pub device: &'a str,
    pub scope: &'a str,
}

impl<'a> Reader<'a> {
    fn of(observation: &'a Observation) -> Reader<'a> {
        Reader {
            device_id: &observation.device_id,
            device: &observation.device,
            scope: &observation.scope,
        }
    }
}

/// What one reading changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Worked {
    /// Holders that were not in the reading before.
    pub came: u32,
    /// Holders that were, and no longer are.
    pub left: u32,
    /// Addresses that have another holder than in the reading before.
    pub changed_hands: Vec<Addr>,
}

/// Work one table of one device into the stays.
///
/// `None` when this reading, or a newer one, was worked in before: a sync goes
/// over the same tables as often as somebody asks for it.
pub fn record(
    store: &Store,
    from: &Reader<'_>,
    kind: ObservationKind,
    at: i64,
    rows: &[Observation],
) -> AppResult<Option<Worked>> {
    store.transaction(|tx| {
        let Some(previous) = note_look(tx, from, kind.as_str(), at)? else {
            return Ok(None);
        };
        let mut watches = watches_of(tx, from, kind.as_str())?;
        let mut open = open_stays(tx, from.device_id, kind.as_str())?;
        let mut seen: HashSet<Key> = HashSet::new();
        let mut fresh: Vec<Key> = Vec::new();
        for row in rows {
            let Ok(address) = net::addr(&row.ip) else {
                continue;
            };
            let watch = match watches.get(&row.interface) {
                Some(watch) => *watch,
                None => {
                    let watch = watch_id(tx, from, kind.as_str(), &row.interface)?;
                    watches.insert(row.interface.clone(), watch);
                    watch
                }
            };
            let key = Key {
                watch,
                family: address.family,
                ip_key: address.key(),
                mac: bare(row.mac.as_deref()),
            };
            if seen.insert(key.clone()) && open.remove(&key).is_none() {
                fresh.push(key);
            }
        }
        let mut worked = Worked {
            came: count(fresh.len()),
            left: count(open.len()),
            changed_hands: Vec::new(),
        };
        // Those who left first: whether somebody was in between is asked of
        // the rows below.
        let mut vacated: HashSet<(i64, String)> = HashSet::new();
        {
            let mut close = tx.prepare_cached(
                "UPDATE ipam_holder SET last_seen = MAX(first_seen, ?2), until = ?3 WHERE id = ?1",
            )?;
            for (key, id) in &open {
                // A stay is open only while it is in the reading before this
                // one, so there was one.
                close.execute(params![id, previous.unwrap_or(at), at])?;
                vacated.insert((key.watch, key.ip_key.clone()));
            }
        }
        for key in fresh {
            if vacated.contains(&(key.watch, key.ip_key.clone()))
                && let Some(address) = address_of(key.family, &key.ip_key)
            {
                worked.changed_hands.push(address);
            }
            match still_there(tx, from.scope, &key, at)? {
                Some(id) => {
                    tx.execute(
                        "UPDATE ipam_holder SET last_seen = NULL, until = NULL WHERE id = ?1",
                        params![id],
                    )?;
                }
                None => {
                    tx.prepare_cached(INSERT)?.execute(params![
                        key.watch,
                        key.family,
                        key.ip_key,
                        key.mac,
                        at,
                        None::<i64>,
                        None::<i64>,
                        previous
                    ])?;
                }
            }
        }
        Ok(Some(worked))
    })
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A holder as one interface of one device shows it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    watch: i64,
    family: u8,
    ip_key: String,
    mac: String,
}

const INSERT: &str =
    "INSERT INTO ipam_holder (watch, family, ip_key, mac, first_seen, last_seen, until, absent_at)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)";

/// One stay of an older version, which did not say when it had not been there.
fn insert(
    conn: &Connection,
    watch: i64,
    address: &Addr,
    mac: &str,
    first_seen: i64,
    last_seen: Option<i64>,
    until: Option<i64>,
) -> rusqlite::Result<()> {
    conn.prepare_cached(INSERT)?.execute(params![
        watch,
        address.family,
        address.key(),
        mac,
        first_seen,
        last_seen,
        until,
        None::<i64>
    ])?;
    Ok(())
}

/// A MAC as it is stored here: hex digits only, lower case.
pub fn bare(mac: Option<&str>) -> String {
    mac.map(|mac| db::bare_mac(mac).to_ascii_lowercase())
        .unwrap_or_default()
}

/// Enter a reading in the runs. Answers with the time of the one before it
/// (`None` inside when it is the first), or `None` when it is not a new one.
fn note_look(
    conn: &Connection,
    from: &Reader<'_>,
    kind: &str,
    at: i64,
) -> rusqlite::Result<Option<Option<i64>>> {
    let newest: Option<(i64, i64)> = conn
        .prepare_cached(
            "SELECT id, to_at FROM ipam_look WHERE device_id = ?1 AND kind = ?2
              ORDER BY to_at DESC LIMIT 1",
        )?
        .query_row(params![from.device_id, kind], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    if let Some((id, to_at)) = newest {
        if to_at >= at {
            return Ok(None);
        }
        if at - to_at <= REMEMBERED_MS {
            conn.prepare_cached(
                "UPDATE ipam_look SET to_at = ?2, readings = readings + 1, device = ?3 WHERE id = ?1",
            )?
            .execute(params![id, at, from.device])?;
            return Ok(Some(Some(to_at)));
        }
    }
    conn.prepare_cached(
        "INSERT INTO ipam_look (scope, kind, device_id, device, from_at, to_at, readings)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5, 1)",
    )?
    .execute(params![from.scope, kind, from.device_id, from.device, at])?;
    Ok(Some(newest.map(|(_, to_at)| to_at)))
}

fn watch_id(
    conn: &Connection,
    from: &Reader<'_>,
    kind: &str,
    interface: &str,
) -> rusqlite::Result<i64> {
    conn.prepare_cached(
        "INSERT INTO ipam_watch (scope, kind, device_id, device, interface)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (device_id, kind, interface) DO UPDATE SET
             scope = excluded.scope, device = excluded.device
         RETURNING id",
    )?
    .query_row(
        params![from.scope, kind, from.device_id, from.device, interface],
        |row| row.get(0),
    )
}

/// The interfaces of a device whose table this is, by name. A device that was
/// renamed is called by its new name from now on, its past included: it is
/// the same box, and nobody looks for it under the old one.
fn watches_of(
    conn: &Connection,
    from: &Reader<'_>,
    kind: &str,
) -> rusqlite::Result<HashMap<String, i64>> {
    conn.prepare_cached(
        "UPDATE ipam_watch SET device = ?3, scope = ?4
          WHERE device_id = ?1 AND kind = ?2 AND (device != ?3 OR scope != ?4)",
    )?
    .execute(params![from.device_id, kind, from.device, from.scope])?;
    let mut statement = conn.prepare_cached(
        "SELECT interface, id FROM ipam_watch WHERE device_id = ?1 AND kind = ?2",
    )?;
    let rows = statement.query_map(params![from.device_id, kind], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    rows.collect()
}

fn open_stays(
    conn: &Connection,
    device_id: &str,
    kind: &str,
) -> rusqlite::Result<HashMap<Key, i64>> {
    let mut statement = conn.prepare_cached(
        "SELECT h.id, h.watch, h.family, h.ip_key, h.mac
           FROM ipam_watch w JOIN ipam_holder h ON h.watch = w.id AND h.last_seen IS NULL
          WHERE w.device_id = ?1 AND w.kind = ?2",
    )?;
    let rows = statement.query_map(params![device_id, kind], |row| {
        Ok((
            Key {
                watch: row.get(1)?,
                family: row.get(2)?,
                ip_key: row.get(3)?,
                mac: row.get(4)?,
            },
            row.get(0)?,
        ))
    })?;
    rows.collect()
}

/// The stay this one goes on with, if it was only missing from a reading or
/// two and nobody else had the address meanwhile — on any router, because a
/// guest who came and went may have talked to the other one.
fn still_there(
    conn: &Connection,
    scope: &str,
    key: &Key,
    at: i64,
) -> rusqlite::Result<Option<i64>> {
    let before: Option<(i64, i64)> = conn
        .prepare_cached(
            "SELECT id, last_seen FROM ipam_holder
              WHERE family = ?1 AND ip_key = ?2 AND last_seen >= ?3 AND watch = ?4 AND mac = ?5
              ORDER BY last_seen DESC LIMIT 1",
        )?
        .query_row(
            params![
                key.family,
                key.ip_key,
                at - REMEMBERED_MS,
                key.watch,
                key.mac
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((id, left_at)) = before else {
        return Ok(None);
    };
    let somebody = conn
        .prepare_cached(
            "SELECT 1 FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch
              WHERE h.family = ?1 AND h.ip_key = ?2 AND h.mac != ?3
                AND (h.last_seen IS NULL OR h.last_seen >= ?4)
                AND w.scope = ?5 AND w.kind != 'before'
              LIMIT 1",
        )?
        .query_row(
            params![key.family, key.ip_key, key.mac, left_at, scope],
            |_| Ok(()),
        )
        .optional()?;
    Ok(somebody.is_none().then_some(id))
}

/// Move what is said to have happened later than now back, so that the last of
/// it was at `latest`: in one table of one device or, without `of`, in all
/// there are.
///
/// Only for [`crate::clock::confirm`]: a clock that is behind leaves the same
/// rows, and then every one of these times is true.
///
/// A computer whose clock was ahead for a while (a wrong date) writes readings
/// of next year. Every true one would come before them and be passed over as
/// an old one, and nobody would be seen to come or go until that year is here.
/// How far the clock was ahead stands nowhere; known
/// is that those readings were before the true one that followed, after the
/// true one before, and as far apart as they say. What an older version kept
/// without a name ([`BEFORE`]) came from the ARP table and moves with it.
pub fn settle_the_clock(
    store: &Store,
    of: Option<(&str, ObservationKind)>,
    latest: i64,
    now: i64,
) -> AppResult<()> {
    let (device_id, kind) = of.map(|(id, kind)| (id, kind.as_str())).unzip();
    let (newest, newest_true): (Option<i64>, Option<i64>) = store.with(|conn| {
        conn.prepare_cached(
            "SELECT MAX(to_at), MAX(CASE WHEN to_at <= ?1 THEN to_at END) FROM ipam_look
              WHERE ?2 IS NULL OR device_id = ?2 AND kind = ?3",
        )?
        .query_row(params![now, device_id, kind], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
    })?;
    let Some(newest) = newest.filter(|newest| *newest > now) else {
        return Ok(());
    };
    let (ahead, floor) = (newest - latest, newest_true.unwrap_or(0));
    // A time that is not known stays unknown.
    let settled = |column: &str| {
        format!("{column} = CASE WHEN {column} > ?1 THEN MAX({column} - ?4, ?5) ELSE {column} END")
    };
    store.transaction(|tx| {
        tx.execute(
            &format!(
                "UPDATE ipam_look SET {}, {}
                  WHERE to_at > ?1 AND (?2 IS NULL OR device_id = ?2 AND kind = ?3)",
                settled("from_at"),
                settled("to_at")
            ),
            params![now, device_id, kind, ahead, floor],
        )?;
        tx.execute(
            &format!(
                "UPDATE ipam_holder SET {}, {}, {}, {}
                  WHERE MAX(first_seen, COALESCE(last_seen, 0), COALESCE(until, 0),
                            COALESCE(absent_at, 0)) > ?1
                    AND watch IN (SELECT id FROM ipam_watch
                                   WHERE ?2 IS NULL OR device_id = ?2
                                     AND (kind = ?3 OR kind = 'before' AND ?3 = 'arp'))",
                settled("first_seen"),
                settled("last_seen"),
                settled("until"),
                settled("absent_at")
            ),
            params![now, device_id, kind, ahead, floor],
        )?;
        Ok(())
    })
}

/// The rows that change as soon as anything is read again: those still open,
/// those that may be taken up again, and those of a later time.
const MAY_CHANGE: &str = "last_seen IS NULL
    OR MAX(first_seen, last_seen, COALESCE(until, 0), COALESCE(absent_at, 0)) > ?1";

/// Keep what [`settle_the_clock`] is about to move, and everything a reading
/// made from now on can change. Answers with the newest stay there is.
pub fn keep_a_way_back(store: &Store, now: i64) -> AppResult<i64> {
    store.transaction(|tx| {
        forget_way_back(tx)?;
        tx.execute(
            &format!("INSERT INTO ipam_holder_undo SELECT * FROM ipam_holder WHERE {MAY_CHANGE}"),
            params![now - REMEMBERED_MS],
        )?;
        tx.execute("INSERT INTO ipam_look_undo SELECT * FROM ipam_look", [])?;
        tx.execute(
            "INSERT INTO ipam_observation_undo
             SELECT scope, body FROM ipam_observation WHERE last_seen > ?1",
            params![now],
        )?;
        tx.query_row("SELECT COALESCE(MAX(id), 0) FROM ipam_holder", [], |row| {
            row.get(0)
        })
    })
}

/// Put back what [`keep_a_way_back`] kept, and drop what was written since.
/// What was kept stays kept until [`forget_the_way_back`], so that this can be
/// done twice.
pub fn go_back(store: &Store, newest_holder: i64) -> AppResult<()> {
    store.transaction(|tx| {
        tx.execute(
            "DELETE FROM ipam_holder WHERE id > ?1",
            params![newest_holder],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO ipam_holder SELECT * FROM ipam_holder_undo",
            [],
        )?;
        tx.execute("DELETE FROM ipam_look", [])?;
        tx.execute("INSERT INTO ipam_look SELECT * FROM ipam_look_undo", [])?;
        let sightings: Vec<Observation> = {
            let mut statement = tx.prepare("SELECT body FROM ipam_observation_undo")?;
            let rows = statement.query_map([], db::observation_of)?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for sighting in &sightings {
            db::write_observation(tx, sighting)?;
        }
        Ok(())
    })
}

/// It can no longer be undone.
pub fn forget_the_way_back(store: &Store) -> AppResult<()> {
    store.transaction(|tx| forget_way_back(tx))
}

fn forget_way_back(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "DELETE FROM ipam_holder_undo;
         DELETE FROM ipam_look_undo;
         DELETE FROM ipam_observation_undo;",
    )
}

/// How many stays and how many runs of readings reach into the time after
/// `now`.
pub fn later_than(store: &Store, now: i64) -> AppResult<(u64, u64)> {
    let count = |sql: &str| -> AppResult<u64> {
        let found: i64 = store.with(|conn| conn.query_row(sql, params![now], |row| row.get(0)))?;
        Ok(found.max(0) as u64)
    };
    Ok((
        count(
            "SELECT COUNT(*) FROM ipam_holder
              WHERE MAX(first_seen, COALESCE(last_seen, 0), COALESCE(until, 0),
                        COALESCE(absent_at, 0)) > ?1",
        )?,
        count("SELECT COUNT(*) FROM ipam_look WHERE to_at > ?1")?,
    ))
}

/// The devices whose tables are open: read, and expected to be read again.
pub fn read_from(store: &Store) -> AppResult<Vec<String>> {
    store.with(|conn| {
        let mut statement = conn.prepare(
            "SELECT DISTINCT w.device_id FROM ipam_watch w
               JOIN ipam_holder h ON h.watch = w.id AND h.last_seen IS NULL",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect()
    })
}

// -------------------------------------------- tables of an unknown time

/// The time a table that was read at `at`, by a clock that was wrong, counts
/// as. `None` when its time is its own.
pub fn untimed(
    store: &Store,
    device_id: &str,
    kind: ObservationKind,
    at: i64,
) -> AppResult<Option<i64>> {
    store.with(|conn| {
        conn.prepare_cached(
            "SELECT counts_as FROM ipam_untimed WHERE device_id = ?1 AND kind = ?2 AND at = ?3",
        )?
        .query_row(params![device_id, kind.as_str(), at], |row| row.get(0))
        .optional()
    })
}

pub fn note_untimed(
    store: &Store,
    device_id: &str,
    kind: ObservationKind,
    at: i64,
    counts_as: i64,
) -> AppResult<()> {
    store.with(|conn| {
        conn.execute(
            "INSERT OR REPLACE INTO ipam_untimed (device_id, kind, at, counts_as)
             VALUES (?1, ?2, ?3, ?4)",
            params![device_id, kind.as_str(), at, counts_as],
        )
    })?;
    Ok(())
}

/// Nobody doubts the tables read up to `now` any more.
pub fn forget_untimed(store: &Store, now: i64) -> AppResult<()> {
    store.with(|conn| conn.execute("DELETE FROM ipam_untimed WHERE at <= ?1", params![now]))?;
    Ok(())
}

/// A table of this device was read by a clock that is right.
pub fn is_timed(store: &Store, device_id: &str, kind: ObservationKind) -> AppResult<()> {
    store.with(|conn| {
        conn.prepare_cached("DELETE FROM ipam_untimed WHERE device_id = ?1 AND kind = ?2")?
            .execute(params![device_id, kind.as_str()])
    })?;
    Ok(())
}

/// A device has left the inventory: nobody reads its tables any more. What
/// they said stays, with the time they were last read and no word on when it
/// ended.
pub fn nobody_looks(store: &Store, device_id: &str) -> AppResult<usize> {
    store.with(|conn| {
        conn.execute(
            "DELETE FROM ipam_untimed WHERE device_id = ?1",
            params![device_id],
        )?;
        conn.execute(
            "UPDATE ipam_holder SET last_seen = MAX(first_seen, COALESCE(
                 (SELECT MAX(l.to_at) FROM ipam_look l JOIN ipam_watch w
                      ON w.device_id = l.device_id AND w.kind = l.kind
                   WHERE w.id = ipam_holder.watch), first_seen))
              WHERE last_seen IS NULL
                AND watch IN (SELECT id FROM ipam_watch WHERE device_id = ?1)",
            params![device_id],
        )
    })
}

/// Everything seen in one namespace, gone with it: the past of a lab that was
/// deleted is nobody's past.
pub fn forget_scope(store: &Store, scope: &str) -> AppResult<usize> {
    store.transaction(|tx| {
        tx.execute(
            "DELETE FROM ipam_holder_undo
              WHERE watch IN (SELECT id FROM ipam_watch WHERE scope = ?1)",
            params![scope],
        )?;
        for table in ["ipam_look_undo", "ipam_observation_undo"] {
            tx.execute(
                &format!("DELETE FROM {table} WHERE scope = ?1"),
                params![scope],
            )?;
        }
        let removed = tx.execute(
            "DELETE FROM ipam_holder WHERE watch IN (SELECT id FROM ipam_watch WHERE scope = ?1)",
            params![scope],
        )?;
        tx.execute("DELETE FROM ipam_watch WHERE scope = ?1", params![scope])?;
        tx.execute("DELETE FROM ipam_look WHERE scope = ?1", params![scope])?;
        Ok(removed)
    })
}

/// The namespaces anything was seen in.
pub fn scopes(store: &Store) -> AppResult<Vec<String>> {
    store.with(|conn| {
        let mut statement = conn.prepare(
            "SELECT DISTINCT scope FROM ipam_watch UNION SELECT DISTINCT scope FROM ipam_look",
        )?;
        let rows = statement.query_map([], |row| row.get(0))?;
        rows.collect()
    })
}

/// Drop what is older than it is worth keeping.
///
/// `private_since` is where the last pass over the changing private MACs
/// ended: only what has come of age since then is looked at, because the rest
/// was judged before and there may be a million of them.
pub fn prune(
    store: &Store,
    floor: i64,
    private_since: i64,
    private_floor: i64,
    now: i64,
) -> AppResult<usize> {
    store.transaction(|tx| {
        let mut removed = tx.execute(
            "DELETE FROM ipam_holder WHERE last_seen IS NOT NULL AND last_seen < ?1",
            params![floor],
        )?;
        tx.execute("DELETE FROM ipam_look WHERE to_at < ?1", params![floor])?;
        // An open stay lasts as long as its router's newest table. When that
        // is too old to keep, so is what it showed.
        removed += tx.execute(
            "DELETE FROM ipam_holder
              WHERE last_seen IS NULL AND watch IN (
                    SELECT w.id FROM ipam_watch w WHERE NOT EXISTS (
                        SELECT 1 FROM ipam_look l
                         WHERE l.device_id = w.device_id AND l.kind = w.kind))",
            [],
        )?;
        // A phone's private address of one day names nobody, and a guest
        // network makes thousands of them a day. One that was there for longer
        // is a machine that has always looked like that; one on an address
        // somebody wrote down is somebody's; and in a lab every MAC is private.
        removed += tx.execute(
            "DELETE FROM ipam_holder
              WHERE last_seen IS NOT NULL AND substr(mac, 2, 1) IN ('2', '6', 'a', 'e')
                AND last_seen >= ?1 AND last_seen < ?2
                AND watch IN (SELECT id FROM ipam_watch WHERE scope = '' AND kind = 'arp')
                AND NOT EXISTS (SELECT 1 FROM ipam_address a
                                 WHERE a.scope = '' AND a.family = ipam_holder.family
                                   AND a.ip_key = ipam_holder.ip_key)
                AND (SELECT MAX(COALESCE(o.last_seen, ?3)) - MIN(o.first_seen)
                       FROM ipam_holder o WHERE o.mac = ipam_holder.mac) < ?4",
            params![private_since, private_floor, now, DAY_MS],
        )?;
        Ok(removed)
    })
}

pub fn count_stays(store: &Store) -> AppResult<u64> {
    let count: i64 = store
        .with(|conn| conn.query_row("SELECT COUNT(*) FROM ipam_holder", [], |row| row.get(0)))?;
    Ok(count.max(0) as u64)
}

// ------------------------------------------------------------------ reading

/// One MAC on one address, as one router saw it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stay {
    pub scope: String,
    /// `None` for what an older version kept: in use, by nobody it could name.
    pub kind: Option<ObservationKind>,
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub address: Addr,
    /// Hex digits only; empty when it is not known.
    pub mac: String,
    pub first_seen: i64,
    pub last_seen: i64,
    pub until: Option<i64>,
    /// The reading before the first one, which did not show it yet.
    pub absent_at: Option<i64>,
    /// In the newest table of a device that is still read.
    pub open: bool,
}

/// Readings of one table close enough together to speak for the time between.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Look {
    pub device_id: String,
    pub device: String,
    #[serde(skip)]
    pub kind: String,
    pub from: i64,
    pub to: i64,
    pub readings: u32,
}

fn address_of(family: u8, key: &str) -> Option<Addr> {
    u128::from_str_radix(key, 16)
        .ok()
        .map(|value| Addr::new(family, value))
}

const STAY: &str = "SELECT w.scope, w.kind, w.device_id, w.device, w.interface,
       h.family, h.ip_key, h.mac, h.first_seen, h.last_seen, h.until,
       (SELECT MAX(l.to_at) FROM ipam_look l WHERE l.device_id = w.device_id AND l.kind = w.kind),
       h.absent_at
  FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch";

fn stay_of(row: &Row<'_>) -> rusqlite::Result<Stay> {
    let kind: String = row.get(1)?;
    let family: u8 = row.get(5)?;
    let key: String = row.get(6)?;
    let first_seen: i64 = row.get(8)?;
    let closed: Option<i64> = row.get(9)?;
    let newest: Option<i64> = row.get(11)?;
    Ok(Stay {
        scope: row.get(0)?,
        kind: ObservationKind::parse(&kind),
        device_id: row.get(2)?,
        device: row.get(3)?,
        interface: row.get(4)?,
        address: address_of(family, &key).ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                6,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::other(format!(
                    "`{key}` is not an address key"
                ))),
            )
        })?,
        mac: row.get(7)?,
        first_seen,
        last_seen: closed.or(newest).unwrap_or(first_seen).max(first_seen),
        until: row.get(10)?,
        absent_at: row.get(12)?,
        open: closed.is_none(),
    })
}

/// Every stay on one address, oldest first.
pub fn stays_of(store: &Store, scope: &str, address: &Addr) -> AppResult<Vec<Stay>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(&format!(
            "{STAY} WHERE h.family = ?1 AND h.ip_key = ?2 AND w.scope = ?3
              ORDER BY h.first_seen, h.id"
        ))?;
        let rows = statement.query_map(params![address.family, address.key(), scope], stay_of)?;
        rows.collect()
    })
}

/// The stays on one address that reach into the time since `since`.
pub fn stays_since(store: &Store, scope: &str, address: &Addr, since: i64) -> AppResult<Vec<Stay>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(&format!(
            "{STAY} WHERE h.family = ?1 AND h.ip_key = ?2 AND w.scope = ?3
                AND w.kind != 'before' AND (h.last_seen IS NULL OR h.last_seen >= ?4)
              ORDER BY h.first_seen, h.id"
        ))?;
        let rows = statement.query_map(
            params![address.family, address.key(), scope, since],
            stay_of,
        )?;
        rows.collect()
    })
}

/// Since when each holder in the newest table of a device has been there, by
/// interface, address and MAC.
pub fn there_since(
    store: &Store,
    device_id: &str,
    kind: ObservationKind,
) -> AppResult<HashMap<(String, String, String), i64>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT w.interface, h.ip_key, h.mac, h.first_seen
               FROM ipam_watch w JOIN ipam_holder h ON h.watch = w.id AND h.last_seen IS NULL
              WHERE w.device_id = ?1 AND w.kind = ?2",
        )?;
        let rows = statement.query_map(params![device_id, kind.as_str()], |row| {
            Ok(((row.get(0)?, row.get(1)?, row.get(2)?), row.get(3)?))
        })?;
        rows.collect()
    })
}

/// The newest reading of one table of one device that was worked in.
pub fn newest_reading_of(
    store: &Store,
    device_id: &str,
    kind: ObservationKind,
) -> AppResult<Option<i64>> {
    store.with(|conn| {
        conn.prepare_cached("SELECT MAX(to_at) FROM ipam_look WHERE device_id = ?1 AND kind = ?2")?
            .query_row(params![device_id, kind.as_str()], |row| row.get(0))
    })
}

/// The newest reading of one kind of table of every device.
pub fn newest_readings(
    store: &Store,
    kind: ObservationKind,
) -> AppResult<std::collections::BTreeMap<String, i64>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT device_id, MAX(to_at) FROM ipam_look WHERE kind = ?1 GROUP BY device_id",
        )?;
        let rows =
            statement.query_map(params![kind.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect()
    })
}

/// The newest reading of anything, by anybody.
pub fn newest_reading(store: &Store) -> AppResult<Option<i64>> {
    store.with(|conn| conn.query_row("SELECT MAX(to_at) FROM ipam_look", [], |row| row.get(0)))
}

/// The readings of these devices, oldest first.
pub fn looks_of(store: &Store, device_ids: &[String]) -> AppResult<Vec<Look>> {
    let mut looks = Vec::new();
    for device_id in device_ids {
        let rows: Vec<Look> = store.with(|conn| {
            let mut statement = conn.prepare_cached(
                "SELECT device_id, device, kind, from_at, to_at, readings FROM ipam_look
                  WHERE device_id = ?1 ORDER BY from_at",
            )?;
            let rows = statement.query_map(params![device_id], |row| {
                Ok(Look {
                    device_id: row.get(0)?,
                    device: row.get(1)?,
                    kind: row.get(2)?,
                    from: row.get(3)?,
                    to: row.get(4)?,
                    readings: row.get(5)?,
                })
            })?;
            rows.collect()
        })?;
        looks.extend(rows);
    }
    looks.sort_by_key(|look| (look.from, look.to));
    Ok(looks)
}

/// Which addresses to look at.
#[derive(Clone, Copy, Debug)]
pub enum Span<'a> {
    Everywhere,
    Block(&'a str, &'a Net),
    One(&'a str, &'a Addr),
}

impl Span<'_> {
    /// The condition on `h` and `w`, and its values.
    fn condition(&self) -> (&'static str, Vec<Box<dyn ToSql>>) {
        match self {
            Span::Everywhere => ("", Vec::new()),
            Span::Block(scope, block) => (
                " AND w.scope = ? AND h.family = ? AND h.ip_key BETWEEN ? AND ?",
                vec![
                    Box::new(scope.to_string()),
                    Box::new(block.family),
                    Box::new(block.key()),
                    Box::new(block.last_key()),
                ],
            ),
            Span::One(scope, address) => (
                " AND w.scope = ? AND h.family = ? AND h.ip_key = ?",
                vec![
                    Box::new(scope.to_string()),
                    Box::new(address.family),
                    Box::new(address.key()),
                ],
            ),
        }
    }
}

/// The addresses more than one holder has been seen on since `since`, and
/// those two devices have configured. Which of them is a conflict is judged by
/// [`crate::conflicts`]; this only keeps it from having to look at all of them.
pub fn shared_since(store: &Store, span: Span<'_>, since: i64) -> AppResult<Vec<(String, Addr)>> {
    let (condition, values) = span.condition();
    let sql = format!(
        "SELECT scope, family, ip_key FROM (
             SELECT w.scope, h.family, h.ip_key, h.mac, w.kind, w.device_id
               FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch
              WHERE h.last_seen IS NULL AND w.kind != 'before'{condition}
             UNION ALL
             SELECT w.scope, h.family, h.ip_key, h.mac, w.kind, w.device_id
               FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch
              WHERE h.last_seen IS NOT NULL AND h.last_seen >= ? AND w.kind = 'arp'{condition})
          GROUP BY scope, family, ip_key
         HAVING COUNT(DISTINCT CASE WHEN mac != '' THEN mac END) > 1
             OR COUNT(DISTINCT CASE kind WHEN 'interface' THEN device_id END) > 1
          ORDER BY scope, family, ip_key"
    );
    let mut all: Vec<&dyn ToSql> = values.iter().map(|value| value.as_ref()).collect();
    all.push(&since);
    all.extend(values.iter().map(|value| value.as_ref()));
    store.with(|conn| {
        let mut statement = conn.prepare(&sql)?;
        let rows = statement.query_map(all.as_slice(), |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, u8>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (scope, family, key) = row?;
            if let Some(address) = address_of(family, &key) {
                found.push((scope, address));
            }
        }
        Ok(found)
    })
}

/// The device whose own interface carries a MAC, and the interface: what makes
/// a MAC in an ARP table one of ours.
#[derive(Clone, Debug, PartialEq)]
pub struct Owner {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    /// The address this MAC was asked about is configured on that device.
    pub has_address: bool,
    /// How many addresses the device has. One that has several is a router
    /// and may answer for others; one that has a single address is a host.
    pub addresses: u32,
}

/// For how many addresses a MAC answers in the newest table of one router: the
/// largest such number there is.
pub fn answers_for(store: &Store, scope: &str, mac: &str, family: u8) -> AppResult<u32> {
    if mac.is_empty() {
        return Ok(0);
    }
    store.with(|conn| {
        conn.prepare_cached(
            "SELECT COALESCE(MAX(n), 0) FROM (
                SELECT COUNT(DISTINCT h.ip_key) AS n
                  FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch
                 WHERE h.mac = ?1 AND h.family = ?3 AND h.last_seen IS NULL
                   AND w.kind = 'arp' AND w.scope = ?2
                 GROUP BY w.device_id)",
        )?
        .query_row(params![mac, scope, family], |row| row.get(0))
    })
}

/// One MAC that answers for many addresses in the newest table of one router.
#[derive(Clone, Debug, PartialEq)]
pub struct Crowd {
    /// One of the addresses it answers for in the block that was asked about.
    pub stay: Stay,
    /// How many there are in that router's table, and in the block.
    pub addresses: u32,
    pub here: u32,
}

/// The MACs that answer for at least `a_crowd` addresses that are not their
/// own, and for one in this block: the largest first, each in the table that
/// shows it with the most.
pub fn crowds_in(store: &Store, scope: &str, block: &Net, a_crowd: u32) -> AppResult<Vec<Crowd>> {
    store.with(|conn| {
        let mut statement = conn.prepare_cached(
            "SELECT COUNT(DISTINCT h.ip_key) AS n,
                    COUNT(DISTINCT CASE WHEN h.ip_key BETWEEN ?3 AND ?4 THEN h.ip_key END) AS here,
                    MIN(CASE WHEN h.ip_key BETWEEN ?3 AND ?4 THEN h.id END)
               FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch
              WHERE h.last_seen IS NULL AND h.family = ?2 AND h.mac != ''
                AND w.kind = 'arp' AND w.scope = ?1
                AND NOT EXISTS (
                    SELECT 1 FROM ipam_holder o JOIN ipam_watch v ON v.id = o.watch
                     WHERE o.mac = h.mac AND o.family = h.family AND o.ip_key = h.ip_key
                       AND o.last_seen IS NULL AND v.kind = 'interface' AND v.scope = w.scope)
              GROUP BY h.mac, w.device_id HAVING n >= ?5 AND here > 0
              ORDER BY n DESC, h.mac",
        )?;
        let rows = statement.query_map(
            params![scope, block.family, block.key(), block.last_key(), a_crowd],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let found: Vec<(u32, u32, i64)> = rows.collect::<rusqlite::Result<_>>()?;
        let mut one = conn.prepare_cached(&format!("{STAY} WHERE h.id = ?1"))?;
        let mut crowds: Vec<Crowd> = Vec::new();
        for (addresses, here, id) in found {
            let stay = one.query_row(params![id], stay_of)?;
            if !crowds.iter().any(|known| known.stay.mac == stay.mac) {
                crowds.push(Crowd {
                    stay,
                    addresses,
                    here,
                });
            }
        }
        Ok(crowds)
    })
}

/// Which managed device a MAC belongs to, from the addresses its interfaces
/// carry. The address asked about decides between two that share one.
pub fn owner_of(
    store: &Store,
    scope: &str,
    mac: &str,
    address: Option<&Addr>,
) -> AppResult<Option<Owner>> {
    if mac.is_empty() {
        return Ok(None);
    }
    let (family, key) = address
        .map(|address| (address.family, address.key()))
        .unwrap_or((0, String::new()));
    store.with(|conn| {
        conn.prepare_cached(
            "SELECT w.device_id, w.device, w.interface, h.family = ?3 AND h.ip_key = ?4,
                    (SELECT COUNT(DISTINCT o.ip_key)
                       FROM ipam_watch v JOIN ipam_holder o ON o.watch = v.id AND o.last_seen IS NULL
                      WHERE v.device_id = w.device_id AND v.kind = 'interface')
               FROM ipam_holder h JOIN ipam_watch w ON w.id = h.watch
              WHERE h.mac = ?1 AND w.kind = 'interface' AND w.scope = ?2
              ORDER BY h.last_seen IS NULL DESC, 4 DESC, h.last_seen DESC, h.id DESC LIMIT 1",
        )?
        .query_row(params![mac, scope, family, key], |row| {
            Ok(Owner {
                device_id: row.get(0)?,
                device: row.get(1)?,
                interface: row.get(2)?,
                has_address: row.get::<_, i64>(3)? != 0,
                addresses: row.get(4)?,
            })
        })
        .optional()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{AddressRecord, Status};

    const T: i64 = 1_766_000_000_000;
    const LAPTOP: &str = "00:1b:21:06:01:01";
    const READER: &str = "00:1b:21:0f:01:02";
    /// The second digit says that a phone made it up for this network.
    const PHONE: &str = "a2:55:10:20:30:40";

    fn store() -> Store {
        let store = Store::in_memory().unwrap();
        db::init(&store).unwrap();
        store
    }

    const DS1: Reader<'static> = Reader {
        device_id: "ds1",
        device: "DS1",
        scope: "",
    };
    const DS2: Reader<'static> = Reader {
        device_id: "ds2",
        device: "DS2",
        scope: "",
    };

    fn entry(from: &Reader<'_>, ip: &str, mac: &str, at: i64) -> Observation {
        Observation {
            ip: ip.to_string(),
            kind: ObservationKind::Arp,
            device_id: from.device_id.to_string(),
            device: from.device.to_string(),
            interface: "Vlan10".into(),
            prefix_len: None,
            cidr: None,
            mac: Some(mac.to_string()),
            vendor: None,
            scope: from.scope.to_string(),
            first_seen: at,
            last_seen: at,
            answered_at: None,
            fixed: false,
            left_over: false,
            admin_up: None,
            oper_up: None,
            collected_at: at,
            collector: "cli".into(),
            current: true,
        }
    }

    /// One reading of an ARP table, `minute` minutes after the first.
    fn read(
        store: &Store,
        from: &Reader<'_>,
        minute: i64,
        table: &[(&str, &str)],
    ) -> Option<Worked> {
        let at = T + minute * MINUTE_MS;
        let rows: Vec<Observation> = table
            .iter()
            .map(|(ip, mac)| entry(from, ip, mac, at))
            .collect();
        record(store, from, ObservationKind::Arp, at, &rows).unwrap()
    }

    /// `(MAC, first, last, until)` in minutes after the first reading.
    fn stays(store: &Store, ip: &str) -> Vec<(String, i64, i64, Option<i64>)> {
        let minute = |at: i64| (at - T) / MINUTE_MS;
        stays_of(store, "", &net::addr(ip).unwrap())
            .unwrap()
            .into_iter()
            .map(|stay| {
                (
                    stay.mac,
                    minute(stay.first_seen),
                    minute(stay.last_seen),
                    stay.until.map(minute),
                )
            })
            .collect()
    }

    fn row(
        mac: &str,
        first: i64,
        last: i64,
        until: Option<i64>,
    ) -> (String, i64, i64, Option<i64>) {
        (bare(Some(mac)), first, last, until)
    }

    #[test]
    fn each_holder_has_its_own_first_and_last_time() {
        let store = store();
        read(&store, &DS1, 0, &[("10.10.10.102", LAPTOP)]);
        read(&store, &DS1, 30, &[("10.10.10.102", LAPTOP)]);
        let worked = read(&store, &DS1, 60, &[("10.10.10.102", READER)]).unwrap();
        assert_eq!((worked.came, worked.left), (1, 1));
        assert_eq!(worked.changed_hands[0].text, "10.10.10.102");
        read(&store, &DS1, 90, &[("10.10.10.102", READER)]);
        assert_eq!(
            stays(&store, "10.10.10.102"),
            [
                row(LAPTOP, 0, 30, Some(60)),
                // Still in the newest table: its last time is that table's.
                row(READER, 60, 90, None),
            ]
        );
    }

    #[test]
    fn a_table_that_was_worked_in_before_is_not_worked_in_again() {
        let store = store();
        read(&store, &DS1, 60, &[("10.10.10.102", LAPTOP)]);
        assert_eq!(read(&store, &DS1, 60, &[("10.10.10.102", READER)]), None);
        assert_eq!(
            read(&store, &DS1, 30, &[("10.10.10.102", READER)]),
            None,
            "an older table cannot say what is true now"
        );
        assert_eq!(stays(&store, "10.10.10.102"), [row(LAPTOP, 60, 60, None)]);
    }

    #[test]
    fn a_phone_that_sleeps_through_a_reading_is_one_stay_and_not_two() {
        let store = store();
        read(&store, &DS1, 0, &[("10.10.20.51", PHONE)]);
        read(&store, &DS1, 30, &[]);
        read(&store, &DS1, 60, &[("10.10.20.51", PHONE)]);
        assert_eq!(stays(&store, "10.10.20.51"), [row(PHONE, 0, 60, None)]);
        // Gone for longer than a table remembers, it went and came again.
        read(&store, &DS1, 90, &[]);
        read(&store, &DS1, 90 + 5 * 60, &[("10.10.20.51", PHONE)]);
        assert_eq!(
            stays(&store, "10.10.20.51"),
            [
                row(PHONE, 0, 60, Some(90)),
                row(PHONE, 90 + 5 * 60, 90 + 5 * 60, None),
            ]
        );
    }

    #[test]
    fn one_who_comes_back_after_somebody_else_begins_a_new_stay() {
        let store = store();
        read(&store, &DS1, 0, &[("10.10.10.102", LAPTOP)]);
        read(&store, &DS1, 10, &[("10.10.10.102", READER)]);
        read(&store, &DS1, 20, &[("10.10.10.102", LAPTOP)]);
        assert_eq!(
            stays(&store, "10.10.10.102"),
            [
                row(LAPTOP, 0, 0, Some(10)),
                row(READER, 10, 10, Some(20)),
                row(LAPTOP, 20, 20, None),
            ]
        );
        // The somebody else may have talked to the other router.
        read(&store, &DS1, 30, &[("10.10.20.51", PHONE)]);
        read(&store, &DS2, 40, &[("10.10.20.51", READER)]);
        read(&store, &DS1, 50, &[]);
        read(&store, &DS1, 60, &[("10.10.20.51", PHONE)]);
        assert_eq!(
            stays(&store, "10.10.20.51").len(),
            3,
            "a stay that goes on would hide the one in between"
        );
    }

    #[test]
    fn readings_far_apart_leave_a_gap_and_readings_close_together_do_not() {
        let store = store();
        for minute in [0, 60, 240, 480] {
            read(&store, &DS1, minute, &[]);
        }
        read(&store, &DS1, 480 + 300, &[]);
        let looks: Vec<(i64, i64, u32)> = looks_of(&store, &["ds1".to_string()])
            .unwrap()
            .iter()
            .map(|look| {
                (
                    (look.from - T) / MINUTE_MS,
                    (look.to - T) / MINUTE_MS,
                    look.readings,
                )
            })
            .collect();
        assert_eq!(looks, [(0, 480, 4), (780, 780, 1)]);
    }

    #[test]
    fn a_device_that_is_not_read_any_more_leaves_an_end_nobody_saw() {
        let store = store();
        read(&store, &DS1, 0, &[("10.10.10.102", LAPTOP)]);
        read(&store, &DS1, 30, &[("10.10.10.102", LAPTOP)]);
        assert_eq!(nobody_looks(&store, "ds1").unwrap(), 1);
        assert_eq!(
            stays(&store, "10.10.10.102"),
            [row(LAPTOP, 0, 30, None)],
            "seen last with the last table, and not known to have gone"
        );
        assert!(!stays_of(&store, "", &net::addr("10.10.10.102").unwrap()).unwrap()[0].open);
    }

    /// What a version that kept one row an address and router had written.
    fn older_version(sightings: &[Observation]) -> Store {
        let store = Store::in_memory().unwrap();
        store
            .with(|conn| {
                conn.execute_batch(
                    "CREATE TABLE ipam_address (
                         id TEXT PRIMARY KEY, scope TEXT NOT NULL, family INTEGER NOT NULL,
                         ip TEXT NOT NULL, ip_key TEXT NOT NULL,
                         prefix_id TEXT NOT NULL DEFAULT '', status TEXT NOT NULL,
                         search TEXT NOT NULL DEFAULT '', body TEXT NOT NULL
                     ) WITHOUT ROWID;
                     CREATE TABLE ipam_observation (
                         id TEXT PRIMARY KEY, scope TEXT NOT NULL, family INTEGER NOT NULL,
                         ip TEXT NOT NULL, ip_key TEXT NOT NULL, kind TEXT NOT NULL,
                         device_id TEXT NOT NULL, interface TEXT NOT NULL,
                         last_seen INTEGER NOT NULL, collected_at INTEGER NOT NULL,
                         search TEXT NOT NULL DEFAULT '', body TEXT NOT NULL
                     ) WITHOUT ROWID;",
                )?;
                for sighting in sightings {
                    let address = net::addr(&sighting.ip).unwrap();
                    let mut body = serde_json::to_value(sighting).unwrap();
                    for later in ["answered_at", "fixed", "admin_up", "oper_up"] {
                        body.as_object_mut().unwrap().remove(later);
                    }
                    conn.execute(
                        "INSERT INTO ipam_observation
                             (id, scope, family, ip, ip_key, kind, device_id, interface,
                              last_seen, collected_at, body)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                        params![
                            db::observation_id(sighting),
                            sighting.scope,
                            address.family,
                            address.text,
                            address.key(),
                            sighting.kind.as_str(),
                            sighting.device_id,
                            sighting.interface,
                            sighting.last_seen,
                            sighting.collected_at,
                            body.to_string(),
                        ],
                    )?;
                }
                Ok(())
            })
            .unwrap();
        store
    }

    #[test]
    fn what_an_older_version_kept_is_carried_over_without_a_word_added() {
        let hour = |hours: i64| T + hours * HOUR_MS;
        let mut sold = entry(&DS1, "10.10.10.102", READER, hour(48));
        // Kept for the address, whoever held it: the reader came at hour 47.
        sold.first_seen = hour(0);
        let mut gone = entry(&DS1, "10.10.10.7", LAPTOP, hour(20));
        gone.first_seen = hour(10);
        gone.current = false;
        gone.collected_at = hour(20);
        let own = Observation {
            kind: ObservationKind::Interface,
            first_seen: hour(1),
            ..entry(&DS1, "10.10.10.2", "00:1b:21:aa:00:00", hour(48))
        };
        // Nobody had answered on this one, and it was kept as a holder.
        let nobody = entry(&DS1, "10.10.10.70", "00:00:00:00:00:00", hour(48));
        let store = older_version(&[sold, gone, own, nobody]);
        db::init(&store).unwrap();
        let kept = stays_of(&store, "", &net::addr("10.10.10.70").unwrap()).unwrap();
        assert_eq!(kept, []);
        let seen = db::observations_of_ip(&store, "", "10.10.10.70").unwrap();
        assert_eq!(seen, [], "nobody uses it");

        let kept = stays_of(&store, "", &net::addr("10.10.10.102").unwrap()).unwrap();
        assert_eq!(kept.len(), 2, "{kept:#?}");
        // The time belongs to nobody in particular, and is kept as that.
        assert_eq!((kept[0].kind, kept[0].mac.as_str()), (None, ""));
        assert_eq!((kept[0].first_seen, kept[0].last_seen), (hour(0), hour(48)));
        // The MAC was seen in one reading, and that is all that is known.
        assert_eq!(kept[1].mac, bare(Some(READER)));
        assert_eq!((kept[1].first_seen, kept[1].open), (hour(48), true));

        // One that had left the table left between its last reading and the
        // newest one.
        let kept = stays_of(&store, "", &net::addr("10.10.10.7").unwrap()).unwrap();
        let last = kept.last().unwrap();
        assert_eq!(
            (last.mac.as_str(), last.last_seen, last.until, last.open),
            (bare(Some(LAPTOP)).as_str(), hour(20), Some(hour(48)), false)
        );
        // An interface has had its address since it was first seen with it.
        let kept = stays_of(&store, "", &net::addr("10.10.10.2").unwrap()).unwrap();
        assert_eq!((kept.len(), kept[0].first_seen), (1, hour(1)));

        // The row a screen shows stops claiming the time for this holder.
        let shown = db::observations_of_ip(&store, "", "10.10.10.102").unwrap();
        assert_eq!(shown[0].first_seen, hour(48));

        // And once is enough.
        let before = count_stays(&store).unwrap();
        db::init(&store).unwrap();
        assert_eq!(count_stays(&store).unwrap(), before);
    }

    #[test]
    fn a_time_an_older_version_kept_without_a_name_is_moved_out_of_the_future_as_well() {
        let ahead = T + 365 * DAY_MS;
        let mut seen = entry(&DS1, "10.10.10.102", READER, ahead + 2 * HOUR_MS);
        seen.first_seen = ahead;
        let store = older_version(&[seen]);
        db::init(&store).unwrap();
        let of = Some(("ds1", ObservationKind::Arp));
        settle_the_clock(&store, of, T - 1, T).unwrap();
        let kept = stays_of(&store, "", &net::addr("10.10.10.102").unwrap()).unwrap();
        let times: Vec<(Option<ObservationKind>, i64, i64)> = kept
            .iter()
            .map(|stay| (stay.kind, stay.first_seen - T, stay.last_seen - T))
            .collect();
        assert_eq!(
            times,
            [
                (None, -1 - 2 * HOUR_MS, -1),
                (Some(ObservationKind::Arp), -1, -1)
            ]
        );
    }

    #[test]
    fn what_is_older_than_it_is_kept_goes_and_a_table_that_ended_goes_with_it() {
        let store = store();
        let day = 24 * 60;
        read(&store, &DS2, 0, &[("10.10.10.9", LAPTOP)]);
        read(&store, &DS1, 0, &[("10.10.10.102", LAPTOP)]);
        read(&store, &DS1, day, &[("10.10.10.102", READER)]);
        read(&store, &DS1, 500 * day, &[("10.10.10.102", READER)]);
        let now = T + 500 * DAY_MS;
        prune(&store, now - 400 * DAY_MS, 0, 0, now).unwrap();
        assert_eq!(
            stays(&store, "10.10.10.102"),
            [row(READER, day, 500 * day, None)],
            "it is still there, however long ago it came"
        );
        assert!(
            stays(&store, "10.10.10.9").is_empty(),
            "nobody has read that router for 500 days"
        );
    }

    #[test]
    fn a_made_up_mac_is_forgotten_early_unless_it_stands_for_something() {
        let store = store();
        const PRINTER: &str = "02:11:22:33:44:55";
        db::put_record(
            &store,
            &AddressRecord {
                ip: "10.10.20.60".into(),
                hostname: "Reception".into(),
                status: Status::Active,
                ..AddressRecord::default()
            },
        )
        .unwrap();
        let lab = Reader {
            device_id: "lab-r1",
            device: "Branch/R1",
            scope: "lab:x3yf9q",
        };
        let day = 24 * 60;
        read(
            &store,
            &DS1,
            0,
            &[
                ("10.10.20.51", PHONE),
                ("10.10.20.60", "a6:55:10:20:30:41"),
                ("10.10.20.70", LAPTOP),
                ("10.10.20.80", PRINTER),
            ],
        );
        read(&store, &DS1, 2 * day, &[("10.10.20.80", PRINTER)]);
        read(&store, &DS1, 2 * day + 10, &[]);
        read(&store, &lab, 0, &[("10.10.20.51", PHONE)]);
        read(&store, &lab, 10, &[]);
        let now = T + 10 * DAY_MS;
        prune(&store, 0, 0, now - 2 * DAY_MS, now).unwrap();
        let left = |scope: &str, ip: &str| {
            stays_of(&store, scope, &net::addr(ip).unwrap())
                .unwrap()
                .len()
        };
        assert_eq!(left("", "10.10.20.51"), 0, "a phone of one afternoon");
        assert_eq!(left("", "10.10.20.60"), 1, "somebody wrote this one down");
        assert_eq!(left("", "10.10.20.70"), 1, "a card that was bought");
        assert_eq!(
            left("", "10.10.20.80"),
            1,
            "it has looked like this for days"
        );
        assert_eq!(left("lab:x3yf9q", "10.10.20.51"), 1, "in a lab all are");
    }

    #[test]
    fn a_lab_that_is_gone_leaves_nothing_behind() {
        let store = store();
        let lab = Reader {
            device_id: "lab-r1",
            device: "Branch/R1",
            scope: "lab:x3yf9q",
        };
        read(&store, &lab, 0, &[("10.10.10.102", LAPTOP)]);
        read(&store, &DS1, 0, &[("10.10.10.102", LAPTOP)]);
        assert_eq!(scopes(&store).unwrap(), ["", "lab:x3yf9q"]);
        assert_eq!(forget_scope(&store, "lab:x3yf9q").unwrap(), 1);
        assert_eq!(scopes(&store).unwrap(), [""]);
        assert_eq!(stays(&store, "10.10.10.102").len(), 1, "the real one stays");
    }

    /// The number in `docs/dev/features/ipam.md` is this one: change both.
    #[test]
    fn a_stay_takes_no_more_room_than_the_specification_promises() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("holders.db")).unwrap();
        db::init(&store).unwrap();
        let size = || -> i64 {
            store
                .with(|conn| {
                    conn.query_row(
                        "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
                        [],
                        |row| row.get(0),
                    )
                })
                .unwrap()
        };
        let before = size();
        // Two hundred clients that come and go again a hundred times.
        for round in 0..100_i64 {
            let table: Vec<(String, String)> = (0..200)
                .map(|client| {
                    (
                        format!("10.10.{}.{}", 20 + round % 4, client + 10),
                        format!("00:1b:21:{:02x}:{client:02x}:01", round % 251),
                    )
                })
                .collect();
            let table: Vec<(&str, &str)> = table
                .iter()
                .map(|(ip, mac)| (ip.as_str(), mac.as_str()))
                .collect();
            read(&store, &DS1, round * 6 * 60, &table);
        }
        let stays = count_stays(&store).unwrap() as i64;
        assert_eq!(stays, 20_000);
        let each = (size() - before) / stays;
        assert!(
            (60..=200).contains(&each),
            "a stay takes {each} bytes with its indexes"
        );
    }
}
