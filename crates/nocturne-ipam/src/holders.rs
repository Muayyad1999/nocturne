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

use crate::db;
use crate::model::{Observation, ObservationKind};
use crate::net::{self, Addr, Net};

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
    until      INTEGER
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
        let mac = bare(sighting.mac.as_deref());
        let watch = watch_id(tx, &seen_from, sighting.kind.as_str(), &sighting.interface)?;
        match sighting.kind {
            // Whoever's hardware it was, the address was this device's on this
            // interface: the time is the holder's own.
            ObservationKind::Interface => {
                insert(
                    tx,
                    watch,
                    &address,
                    &mac,
                    sighting.first_seen,
                    None,
                    None,
                )?;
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
                        None::<i64>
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
    "INSERT INTO ipam_holder (watch, family, ip_key, mac, first_seen, last_seen, until)
     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)";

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
        until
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

/// A device has left the inventory: nobody reads its tables any more. What
/// they said stays, with the time they were last read and no word on when it
/// ended.
pub fn nobody_looks(store: &Store, device_id: &str) -> AppResult<usize> {
    store.with(|conn| {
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
    let count: i64 = store.with(|conn| {
        conn.query_row("SELECT COUNT(*) FROM ipam_holder", [], |row| row.get(0))
    })?;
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
       (SELECT MAX(l.to_at) FROM ipam_look l WHERE l.device_id = w.device_id AND l.kind = w.kind)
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
                Box::new(std::io::Error::other(format!("`{key}` is not an address key"))),
            )
        })?,
        mac: row.get(7)?,
        first_seen,
        last_seen: closed.or(newest).unwrap_or(first_seen).max(first_seen),
        until: row.get(10)?,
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
pub fn stays_since(
    store: &Store,
    scope: &str,
    address: &Addr,
    since: i64,
) -> AppResult<Vec<Stay>> {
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
