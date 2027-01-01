//! Reconciliation: the plan on one side, the network on the other.
//!
//! Three calls live here and they are deliberately different things.
//!
//! * [`sync`] refreshes the **evidence** from what was collected; it reads no
//!   device ([`crate::reread`] does). Collected interface addresses and ARP
//!   entries become observations; an interface address that is no longer
//!   configured disappears; an ARP sighting nobody has refreshed within the
//!   window is forgotten, and who had the address stays in
//!   [`crate::holders`]. The only records it writes are `discovered`
//!   prefixes, which say in their own `source` that nobody has confirmed
//!   them, and it never touches a field a person filled in.
//! * [`reconcile`] compares the two and **reports**. Nothing is written. It
//!   also says what it was looking at — which devices were collected and
//!   when — because "nothing has answered on this address" means nothing
//!   without that.
//! * [`learn`] is the one call that turns evidence into records, and it shows
//!   what it would create before it creates anything.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::{App, AppResult};
use serde::{Deserialize, Serialize};

use crate::addresses::{self, Besides};
use crate::clock::{self, Clock, Doubt};
use crate::collected::{self, DeviceCoverage, Harvest};
use crate::holders::{self, DAY_MS, Reader};
use crate::model::{
    AddressRecord, Conflict, Observation, ObservationKind, Prefix, Settings, Sighting, Source,
    Status, VlanRecord,
};
use crate::net::{self, Net};
use crate::prefixes::{self, Entry};
use crate::{conflicts, db, taken};

/// How many rows a report carries before it says it is truncated.
const MAX_ROWS: usize = 500;

// ------------------------------------------------------------------- sync

#[derive(Debug, Serialize)]
pub struct SyncResult {
    pub at: i64,
    /// Why the clock of this computer is not believed, when it is not: nothing
    /// was added to the history then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock: Option<Doubt>,
    /// Tables that had not been worked through before. Zero says that nothing
    /// was collected since the last time, and nothing here is news.
    pub tables_new: u32,
    /// When the oldest and the newest of the tables behind this were read
    /// from their devices. A sync reads none itself.
    pub oldest_table: Option<i64>,
    pub newest_table: Option<i64>,
    /// Prefixes created because an address was seen inside them and no
    /// prefix on record contained it. They carry `source: discovered`.
    pub prefixes_added: u32,
    /// Discovered prefixes whose evidence was refreshed.
    pub prefixes_refreshed: u32,
    /// Observations gone through (configured addresses and ARP sightings).
    pub addresses_updated: u32,
    /// Addresses that have another holder than in the reading before.
    pub addresses_changed_hands: u32,
    /// ARP sightings forgotten because nothing refreshed them in time.
    pub addresses_aged_out: u32,
    /// Interface addresses that are no longer configured anywhere.
    pub addresses_withdrawn: u32,
    /// Distinct VLANs seen. A sync writes no VLAN records.
    pub vlans_updated: u32,
    /// Addresses left out on purpose: link-local, loopback, unspecified, and
    /// those of groups.
    pub skipped_addresses: u32,
    pub devices: Vec<DeviceCoverage>,
    pub conflicts: Vec<Conflict>,
}

/// Only one sync at a time, and nothing else that writes blocks beside it.
///
/// Discovering a prefix is a read followed by an insert: ask whether anything
/// on record covers this block, and write one if not. Two syncs at once both
/// read "nothing covers 10.10.99.0/24" and both write it, so the namespace
/// ends up with two rows for one block — and the next `ipam.prefix.save`
/// refuses to document it, because it has found a duplicate of itself. That
/// is easy to hit: the watcher syncs by itself a moment after a collection,
/// so anybody who presses Sync at the wrong time collides with it.
///
/// Serialising is the whole fix, and costs nothing worth having: a sync is a
/// reconciliation of the entire namespace, so two of them running together
/// was never the intention. The second waits, then finds the prefixes the
/// first wrote and refreshes their evidence instead of duplicating them. A
/// block somebody documents, splits or learns at that moment is the same read
/// and the same insert, and so is the first free address somebody is given, so
/// those wait as well.
#[derive(Default)]
pub struct SyncState {
    running: std::sync::Mutex<()>,
    so_far: std::sync::Mutex<Totals>,
    /// Held from looking for a running re-read until the new one is listed,
    /// so that two presses at one moment cannot both find none.
    pub starting: std::sync::Mutex<()>,
}

/// What all syncs together have changed since the application started.
///
/// Reading the devices takes minutes, and the watcher works through their
/// tables while they come in. By the end there is nothing left to do, and an
/// answer made from the last sync alone would say that nothing changed. The
/// difference between two of these says what did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub prefixes_added: u32,
    pub addresses_changed_hands: u32,
    pub addresses_withdrawn: u32,
    pub addresses_aged_out: u32,
}

impl Totals {
    fn and(self, result: &SyncResult) -> Totals {
        Totals {
            prefixes_added: self.prefixes_added.wrapping_add(result.prefixes_added),
            addresses_changed_hands: self
                .addresses_changed_hands
                .wrapping_add(result.addresses_changed_hands),
            addresses_withdrawn: self
                .addresses_withdrawn
                .wrapping_add(result.addresses_withdrawn),
            addresses_aged_out: self
                .addresses_aged_out
                .wrapping_add(result.addresses_aged_out),
        }
    }

    pub fn since(self, then: Totals) -> Totals {
        Totals {
            prefixes_added: self.prefixes_added.wrapping_sub(then.prefixes_added),
            addresses_changed_hands: self
                .addresses_changed_hands
                .wrapping_sub(then.addresses_changed_hands),
            addresses_withdrawn: self
                .addresses_withdrawn
                .wrapping_sub(then.addresses_withdrawn),
            addresses_aged_out: self
                .addresses_aged_out
                .wrapping_sub(then.addresses_aged_out),
        }
    }
}

pub fn totals(app: &App) -> Totals {
    *app.state::<SyncState>()
        .so_far
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Do `work` while no sync is running, and no other work of this kind.
pub fn alone<T>(app: &App, work: impl FnOnce() -> T) -> T {
    let state = app.state::<SyncState>();
    // A poisoned lock still serialises; a panicking sync is not a reason to
    // start allowing two at once.
    let _only_one = state
        .running
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    work()
}

/// Pull everything the devices said into observations.
pub fn sync(app: &App, settings: &Settings, device_ids: &[String]) -> AppResult<SyncResult> {
    alone(app, || {
        let result = sync_alone(app, settings, device_ids)?;
        let state = app.state::<SyncState>();
        let mut so_far = state
            .so_far
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *so_far = so_far.and(&result);
        drop(so_far);
        Ok(result)
    })
}

fn sync_alone(app: &App, settings: &Settings, device_ids: &[String]) -> AppResult<SyncResult> {
    let harvest = collected::harvest(app, device_ids)?;
    // After the harvest: a table that has just been read is not from the future.
    let clock = clock::look(app)?;
    let now = clock.present();
    let tables = || {
        harvest
            .coverage
            .iter()
            .flat_map(|row| [row.interfaces_at, row.arp_at])
            .flatten()
    };
    let mut result = SyncResult {
        at: clock.now,
        clock: clock.doubt.clone(),
        tables_new: 0,
        oldest_table: tables().min(),
        newest_table: tables().max(),
        prefixes_added: 0,
        prefixes_refreshed: 0,
        addresses_updated: 0,
        addresses_changed_hands: 0,
        addresses_aged_out: 0,
        addresses_withdrawn: 0,
        vlans_updated: 0,
        skipped_addresses: harvest.skipped_addresses,
        devices: harvest.coverage.clone(),
        conflicts: Vec::new(),
    };

    let mut rows: BTreeMap<(&str, ObservationKind), Vec<Observation>> = BTreeMap::new();
    for observation in harvest.interfaces.iter().chain(&harvest.arp) {
        rows.entry((&observation.device_id, observation.kind))
            .or_default()
            .push(observation.clone());
    }
    // The oldest reading this sync goes on from: a stay it ends may have
    // ended as long ago as that.
    let mut goes_on_from: Option<i64> = None;
    for coverage in &harvest.coverage {
        for (kind, read_at) in coverage.tables() {
            // Never read: what was stored before stays, because a failed read
            // is not an empty one.
            let Some(at) = read_at else { continue };
            let fresh = rows
                .remove(&(&coverage.device_id, kind))
                .unwrap_or_default();
            let before = work_in(app, &clock, coverage, kind, at, fresh, &mut result)?;
            goes_on_from = goes_on_from.into_iter().chain(before).min();
        }
    }
    db::mark_left_over(app.store())?;
    // A clock nobody believes does not say that anything is old.
    if clock.doubt.is_none() {
        if let Some(old_by) = clock.for_deleting(app) {
            let floor = prefixes::arp_floor(settings, old_by);
            result.addresses_aged_out = count_of(db::prune_stale_arp(app.store(), floor)?);
            forget_old_holders(app, settings, old_by, goes_on_from)?;
        }
        clock.keep(app)?;
    }
    // Which addresses are taken without answering is in the configurations.
    taken::refresh(app, device_ids)?;

    // ---- prefixes nothing on record covers
    let discovery = discover_prefixes(app, &harvest)?;
    for candidate in discovery {
        match candidate.existing {
            Some(id) => {
                let mut prefix: Prefix = match app.store().get(db::PREFIXES, &id)? {
                    Some(prefix) => prefix,
                    None => continue,
                };
                // A discovered prefix keeps its evidence up to date. A prefix
                // a person has touched is left exactly as they left it.
                if prefix.source == Source::Discovered {
                    prefix.discovered_from = candidate.from;
                    prefix.updated_at = now;
                    app.store().put(db::PREFIXES, &prefix.id, &prefix)?;
                    result.prefixes_refreshed += 1;
                }
            }
            None => {
                let prefix = Prefix {
                    id: db::new_id(),
                    cidr: candidate.cidr,
                    name: String::new(),
                    description: String::new(),
                    site: candidate.site,
                    vlan_id: None,
                    role: None,
                    gateway: None,
                    dhcp: None,
                    tags: Vec::new(),
                    source: Source::Discovered,
                    discovered_from: candidate.from,
                    created_at: now,
                    updated_at: now,
                };
                app.store().put(db::PREFIXES, &prefix.id, &prefix)?;
                result.prefixes_added += 1;
            }
        }
    }

    let vlans = collected::vlan_sightings(app)?;
    let distinct: BTreeSet<(String, u16)> = vlans
        .iter()
        .map(|sighting| (sighting.device.scope.clone(), sighting.vid))
        .collect();
    result.vlans_updated = count_of(distinct.len());

    let entries = prefixes::load(app)?;
    result.conflicts = conflicts::detect(app, settings, &entries)?.open();
    Ok(result)
}

/// Work one table of one device into the evidence. Answers with the time of the
/// reading before it, when it was a new one and there was one.
fn work_in(
    app: &App,
    clock: &Clock,
    device: &DeviceCoverage,
    kind: ObservationKind,
    at: i64,
    mut fresh: Vec<Observation>,
    result: &mut SyncResult,
) -> AppResult<Option<i64>> {
    let store = app.store();
    let reader = Reader {
        device_id: &device.device_id,
        device: &device.device,
        scope: &device.scope,
    };
    let worked_through = holders::newest_reading_of(store, &device.device_id, kind)?;
    // A table read while the clock was wrong says who is there and not since
    // when, and still does when the clock is right again.
    let mut counts_as = holders::untimed(store, &device.device_id, kind, at)?;
    if counts_as.is_none() && clock.doubt.is_some() && worked_through != Some(at) {
        counts_as = Some(clock.ageing());
        holders::note_untimed(store, &device.device_id, kind, at, clock.ageing())?;
    }
    // The last table there is, of a time before one that was worked through:
    // the clock went back in between, and it is not that old. Or of a time
    // that is not here yet, and the reading of it was moved: it counts as that.
    let of_then = match worked_through {
        Some(newest) if newest > at => Some(newest),
        worked_through if clock.doubt.is_none() && at > clock.now && worked_through != Some(at) => {
            worked_through.or(Some(clock.now))
        }
        _ => None,
    };
    let counts_as = counts_as.or(of_then.map(|then| then.min(clock.present())));
    if let Some(counts_as) = counts_as {
        for observation in &mut fresh {
            observation.move_by(counts_as - at);
        }
    }
    let is_new = counts_as.is_none()
        && clock.doubt.is_none()
        && at <= clock.now
        && worked_through.is_none_or(|newest| newest < at);
    if is_new {
        // The table before this one, when it was never worked through: two
        // collections close together, or an application that was closed on
        // the first.
        if let Some((before, rows)) = collected::table_before(app, device, kind)?
            && before < at
            && holders::untimed(store, &device.device_id, kind, before)?.is_none()
            && let Some(worked) = holders::record(store, &reader, kind, before, &rows)?
        {
            result.tables_new += 1;
            result.addresses_changed_hands += count_of(worked.changed_hands.len());
        }
        if let Some(worked) = holders::record(store, &reader, kind, at, &fresh)? {
            result.tables_new += 1;
            result.addresses_changed_hands += count_of(worked.changed_hands.len());
        }
        holders::is_timed(store, &device.device_id, kind)?;
    }

    // Since when is asked of the holders, because it belongs to one of them:
    // what is on an address now has not been there since its predecessor was.
    let since = holders::there_since(store, &device.device_id, kind)?;
    for observation in &mut fresh {
        let key = (
            observation.interface.clone(),
            net::addr(&observation.ip)?.key(),
            holders::bare(observation.mac.as_deref()),
        );
        if let Some(first_seen) = since.get(&key) {
            observation.first_seen = observation.first_seen.min(*first_seen);
        }
    }
    let known: BTreeMap<String, Observation> =
        db::observations_of_device(store, &device.device_id, kind)?
            .into_iter()
            .map(|observation| (db::observation_id(&observation), observation))
            .collect();
    let mut fresh: BTreeMap<String, Observation> = fresh
        .into_iter()
        .map(|observation| (db::observation_id(&observation), observation))
        .collect();
    result.addresses_updated += count_of(fresh.len());
    let gone = known.iter().filter(|(id, _)| !fresh.contains_key(*id));
    match kind {
        // The interface table is the whole truth: what is not in it any more
        // is not configured any more.
        ObservationKind::Interface => result.addresses_withdrawn += count_of(gone.count()),
        // ARP entries come and go, so they age rather than vanish: what left
        // the table keeps its last_seen and stops being current.
        ObservationKind::Arp => {
            let gone: Vec<(String, Observation)> = gone
                .map(|(id, earlier)| {
                    let mut earlier = earlier.clone();
                    earlier.current = false;
                    earlier.last_seen = earlier.last_seen.min(clock.present());
                    (id.clone(), earlier)
                })
                .collect();
            fresh.extend(gone);
        }
    }
    // A sync goes over every table there is, and most of them are the ones it
    // went over before.
    if fresh != known {
        let rows: Vec<Observation> = fresh.into_values().collect();
        db::replace_device_observations(store, &device.device_id, kind, &rows)?;
    }
    Ok(worked_through.filter(|_| is_new))
}

/// Until when the changing private MACs were gone through, and when all of
/// them were last.
const PRIVATE_PASS: &str = "ipam.holders.private_pass";
/// Until when everybody was struck off.
const ALL_FORGOTTEN: &str = "ipam.holders.forgotten";

/// Both marks as they are, for when times that were moved are moved back.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Marks {
    private_pass: Option<(i64, i64)>,
    forgotten: Option<i64>,
}

impl Marks {
    pub fn of(app: &App) -> AppResult<Marks> {
        Ok(Marks {
            private_pass: app.store().kv_get(PRIVATE_PASS)?,
            forgotten: app.store().kv_get(ALL_FORGOTTEN)?,
        })
    }

    pub fn put_back(&self, app: &App) -> AppResult<()> {
        let store = app.store();
        match &self.private_pass {
            Some(mark) => store.kv_set(PRIVATE_PASS, mark)?,
            None => store.kv_delete(PRIVATE_PASS)?,
        }
        match &self.forgotten {
            Some(mark) => store.kv_set(ALL_FORGOTTEN, mark),
            None => store.kv_delete(ALL_FORGOTTEN),
        }
    }
}

/// Forget who had an address when it is too long ago to be worth keeping.
/// `goes_on_from` is the oldest reading the tables of this sync followed.
fn forget_old_holders(
    app: &App,
    settings: &Settings,
    now: i64,
    goes_on_from: Option<i64>,
) -> AppResult<()> {
    let store = app.store();
    let days = |days: u32| now - i64::from(days) * DAY_MS;
    let private_floor = days(settings.keep_private_days);
    let (since, all_at): (i64, i64) = store.kv_get(PRIVATE_PASS)?.unwrap_or_default();
    // A clock that was ahead has struck off everybody until now, and not
    // those who are still to come.
    let (since, forgotten) = (
        since.min(now),
        forgotten_before(app)?.unwrap_or_default().min(now),
    );
    // Each pass looks at what has come of age since the last one, and at what
    // ended in the past just now: a router that was not read for a week still
    // had everybody of that day open. Once a day everything is looked at,
    // because a record that kept a holder may have been deleted.
    let everything = now - all_at >= DAY_MS || all_at > now;
    holders::prune(
        store,
        days(settings.keep_holders_days),
        if everything {
            0
        } else {
            since
                .min(private_floor)
                .min(goes_on_from.unwrap_or(private_floor))
        },
        private_floor,
        now,
    )?;
    store.kv_set(
        ALL_FORGOTTEN,
        &days(settings.keep_holders_days).max(forgotten),
    )?;
    // Who was struck off does not come back when somebody has them kept for
    // longer from today on, so the mark only ever moves forward.
    store.kv_set(
        PRIVATE_PASS,
        &(
            private_floor.max(since),
            if everything { now } else { all_at },
        ),
    )
}

/// The moment before which whoever had an address and left is no longer on
/// record. How often a router was read then may still be.
pub fn forgotten_before(app: &App) -> AppResult<Option<i64>> {
    app.store().kv_get(ALL_FORGOTTEN)
}

/// The moment before which a private MAC that came and went is no longer on
/// record. An answer about an earlier time has to say so.
pub fn private_forgotten_before(app: &App) -> AppResult<Option<i64>> {
    let pass: Option<(i64, i64)> = app.store().kv_get(PRIVATE_PASS)?;
    Ok(pass.map(|(until, _)| until))
}

/// A network an interface is configured in that no prefix on record covers.
#[derive(Debug)]
struct Candidate {
    cidr: String,
    site: Option<String>,
    from: Vec<Sighting>,
    /// The id of the prefix with exactly this block, if there is one.
    existing: Option<String>,
}

fn discover_prefixes(app: &App, harvest: &Harvest) -> AppResult<Vec<Candidate>> {
    let entries = prefixes::load(app)?;
    let devices = collected::devices(app)?;
    let mut candidates: BTreeMap<(String, String), Candidate> = BTreeMap::new();
    for observation in &harvest.interfaces {
        // Without a mask there is no network to infer, and guessing one would
        // be exactly the kind of invention this project refuses.
        let Some(len) = observation.prefix_len else {
            continue;
        };
        let Ok(address) = net::addr(&observation.ip) else {
            continue;
        };
        let block = Net {
            family: address.family,
            base: address.value & !net::low_mask(if address.family == 4 { 32 } else { 128 } - len),
            len,
        };
        let scope = observation.scope.clone();
        if prefixes::containing(&entries, &scope, &address).is_some() {
            continue;
        }
        let site = if scope.is_empty() {
            devices
                .iter()
                .find(|device| device.id == observation.device_id)
                .map(|device| device.site.clone())
                .filter(|site| !site.is_empty())
        } else {
            Some(scope.clone())
        };
        let sighting = Sighting {
            device_id: observation.device_id.clone(),
            device: observation.device.clone(),
            interface: observation.interface.clone(),
            cidr: observation
                .cidr
                .clone()
                .unwrap_or_else(|| observation.ip.clone()),
            collected_at: observation.collected_at,
        };
        let key = (scope.clone(), block.cidr());
        match candidates.get_mut(&key) {
            Some(candidate) => candidate.from.push(sighting),
            None => {
                let existing = entries
                    .iter()
                    .find(|entry| entry.scope == scope && entry.net == block)
                    .map(|entry| entry.prefix.id.clone());
                candidates.insert(
                    key,
                    Candidate {
                        cidr: block.cidr(),
                        site,
                        from: vec![sighting],
                        existing,
                    },
                );
            }
        }
    }
    Ok(candidates.into_values().collect())
}

// -------------------------------------------------------------- reconcile

/// What was looked at. Without this, "nothing has answered on that address"
/// is an opinion.
#[derive(Debug, Serialize)]
pub struct Coverage {
    pub devices_total: u32,
    pub devices_with_addresses: u32,
    pub devices_never_collected: u32,
    pub oldest_collection: Option<i64>,
    pub newest_collection: Option<i64>,
    pub devices: Vec<DeviceCoverage>,
}

/// An address the network shows and nobody wrote down.
#[derive(Debug, Serialize)]
pub struct Undocumented {
    pub ip: String,
    pub scope: String,
    pub prefix_id: Option<String>,
    pub prefix: Option<String>,
    /// True when even the prefix it falls in is only `discovered`.
    pub prefix_documented: bool,
    pub observations: Vec<Observation>,
    pub summary: String,
}

/// An address somebody wrote down that the network has never shown.
#[derive(Debug, Serialize)]
pub struct Unobserved {
    pub ip: String,
    pub scope: String,
    pub prefix_id: Option<String>,
    pub prefix: Option<String>,
    pub hostname: String,
    pub status: Status,
    pub documented_at: i64,
    /// `None` means it has never been seen at all.
    pub last_seen: Option<i64>,
    /// Whether anything that could have seen it was ever collected — the
    /// difference between "it is not there" and "we never looked".
    pub had_coverage: bool,
    pub summary: String,
}

/// A record and the network disagreeing about one address.
#[derive(Debug, Serialize)]
pub struct Mismatch {
    pub ip: String,
    pub scope: String,
    pub field: String,
    pub documented: String,
    pub observed: String,
    /// The names of the two devices, where `field` is `device` and the two
    /// above are ids. The documented one is absent when the inventory no
    /// longer has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documented_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_name: Option<String>,
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub collected_at: i64,
}

/// An interface whose mask is not the length of the prefix it sits in.
#[derive(Debug, Serialize)]
pub struct MaskMismatch {
    pub ip: String,
    pub prefix_id: String,
    pub prefix: String,
    pub prefix_len: u8,
    pub configured_len: u8,
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub collected_at: i64,
}

#[derive(Debug, Serialize)]
pub struct PrefixNote {
    pub id: String,
    pub cidr: String,
    pub site: Option<String>,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct Reconciliation {
    pub at: i64,
    pub coverage: Coverage,
    pub undocumented: Vec<Undocumented>,
    pub unobserved: Vec<Unobserved>,
    pub mismatches: Vec<Mismatch>,
    pub mask_mismatches: Vec<MaskMismatch>,
    /// Prefixes that exist only because something was seen inside them.
    pub prefixes_not_documented: Vec<PrefixNote>,
    /// Documented prefixes nothing has ever been seen in.
    pub prefixes_without_evidence: Vec<PrefixNote>,
    pub conflicts: Vec<Conflict>,
    /// Any list that hit its cap.
    pub truncated: Vec<String>,
    /// What this report will not decide, and why.
    pub refused: Vec<String>,
}

/// Compare the records with the evidence. Writes nothing.
pub fn reconcile(app: &App, settings: &Settings, site: Option<&str>) -> AppResult<Reconciliation> {
    let clock = clock::look(app)?;
    let now = clock.present();
    let floor = prefixes::arp_floor(settings, clock.ageing());
    let entries = prefixes::load(app)?;
    let conflicts = conflicts::detect(app, settings, &entries)?;
    let coverage_rows = collected::harvest(app, &[])?.coverage;

    let in_site = |entry: &Entry| match site {
        Some(site) => entry.prefix.site.as_deref() == Some(site),
        None => true,
    };

    let mut report = Reconciliation {
        at: now,
        coverage: Coverage {
            devices_total: u32::try_from(coverage_rows.len()).unwrap_or(u32::MAX),
            devices_with_addresses: u32::try_from(
                coverage_rows
                    .iter()
                    .filter(|row| row.addresses_configured > 0)
                    .count(),
            )
            .unwrap_or(u32::MAX),
            devices_never_collected: u32::try_from(
                coverage_rows
                    .iter()
                    .filter(|row| row.interfaces_at.is_none())
                    .count(),
            )
            .unwrap_or(u32::MAX),
            oldest_collection: coverage_rows.iter().filter_map(|row| row.interfaces_at).min(),
            newest_collection: coverage_rows.iter().filter_map(|row| row.interfaces_at).max(),
            devices: coverage_rows,
        },
        undocumented: Vec::new(),
        unobserved: Vec::new(),
        mismatches: Vec::new(),
        mask_mismatches: Vec::new(),
        prefixes_not_documented: Vec::new(),
        prefixes_without_evidence: Vec::new(),
        conflicts: conflicts.open(),
        truncated: Vec::new(),
        refused: vec![
            "An address configured on a device but absent from the plan may be a device to reconfigure or a plan to update: which one is a decision, so it is only reported.".to_string(),
            "A record the network has never shown is not deleted; it may be a host that is switched off, or a plan for next week.".to_string(),
            "Where a record and a device disagree, the record is left exactly as it was written.".to_string(),
            "A discovered block is never promoted to a documented one by itself.".to_string(),
        ],
    };

    // ---- observations with no record
    let mut by_address: BTreeMap<(String, String), Vec<Observation>> = BTreeMap::new();
    for observation in db::all_observations(app.store())? {
        if observation.kind == ObservationKind::Arp && observation.last_seen < floor {
            continue;
        }
        by_address
            .entry((observation.scope.clone(), observation.ip.clone()))
            .or_default()
            .push(observation);
    }
    for ((scope, ip), observations) in &by_address {
        let Ok(address) = net::addr(ip) else { continue };
        let entry = prefixes::containing(&entries, scope, &address);
        if let Some(entry) = entry
            && !in_site(entry)
        {
            continue;
        }
        if entry.is_none() && site.is_some() {
            continue;
        }
        // The mask the interface carries against the prefix it falls in.
        if let Some(entry) = entry {
            for observation in observations {
                if let Some(len) = observation.prefix_len
                    && len != entry.net.len
                    && report.mask_mismatches.len() < MAX_ROWS
                {
                    report.mask_mismatches.push(MaskMismatch {
                        ip: ip.clone(),
                        prefix_id: entry.prefix.id.clone(),
                        prefix: entry.prefix.cidr.clone(),
                        prefix_len: entry.net.len,
                        configured_len: len,
                        device_id: observation.device_id.clone(),
                        device: observation.device.clone(),
                        interface: observation.interface.clone(),
                        collected_at: observation.collected_at,
                    });
                }
            }
        }
        let record = db::record(app.store(), scope, ip)?;
        match record {
            None => {
                if report.undocumented.len() >= MAX_ROWS {
                    continue;
                }
                let configured: Vec<&Observation> = observations
                    .iter()
                    .filter(|observation| observation.kind == ObservationKind::Interface)
                    .collect();
                let summary = match configured.first() {
                    Some(observation) => format!(
                        "{} is configured on {} ({}) and is not in the plan",
                        ip, observation.device, observation.interface
                    ),
                    None => format!(
                        "{} answered on {} and is not in the plan",
                        ip,
                        observations
                            .iter()
                            .map(|observation| observation.device.as_str())
                            .collect::<BTreeSet<_>>()
                            .into_iter()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                };
                report.undocumented.push(Undocumented {
                    ip: ip.clone(),
                    scope: scope.clone(),
                    prefix_id: entry.map(|entry| entry.prefix.id.clone()),
                    prefix: entry.map(|entry| entry.prefix.cidr.clone()),
                    prefix_documented: entry
                        .map(|entry| entry.prefix.source == Source::Manual)
                        .unwrap_or(false),
                    observations: observations.clone(),
                    summary,
                });
            }
            Some(record) => {
                let mut composed = [addresses::compose(
                    &address,
                    scope,
                    Some(&record),
                    observations,
                    entry,
                    Besides::default(),
                )];
                addresses::name_devices(app, &mut composed);
                let [composed] = composed;
                for disagreement in composed.disagreements {
                    if report.mismatches.len() >= MAX_ROWS {
                        break;
                    }
                    report.mismatches.push(Mismatch {
                        ip: ip.clone(),
                        scope: scope.clone(),
                        field: disagreement.field,
                        documented: disagreement.documented,
                        observed: disagreement.observed,
                        documented_name: disagreement.documented_name,
                        observed_name: disagreement.observed_name,
                        device_id: disagreement.device_id,
                        device: disagreement.device,
                        interface: disagreement.interface,
                        collected_at: disagreement.collected_at,
                    });
                }
            }
        }
    }

    // ---- records nothing has shown
    for record in db::all_records(app.store())? {
        let Ok(address) = net::addr(&record.ip) else {
            continue;
        };
        let entry = prefixes::containing(&entries, &record.scope, &address);
        if let Some(entry) = entry
            && !in_site(entry)
        {
            continue;
        }
        if entry.is_none() && site.is_some() {
            continue;
        }
        let observations = db::observations_of_ip(app.store(), &record.scope, &record.ip)?;
        let last_seen = observations
            .iter()
            .filter(|observation| {
                observation.kind == ObservationKind::Interface || observation.last_seen >= floor
            })
            .map(|observation| observation.last_seen)
            .max();
        if last_seen.is_some() {
            continue;
        }
        // Could anything have seen it? Only a device configured in the same
        // prefix is in a position to.
        let had_coverage = match entry {
            Some(entry) => {
                !db::interfaces_in(app.store(), &record.scope, &entry.net, 1)?.is_empty()
            }
            None => false,
        };
        let ever = observations.iter().map(|o| o.last_seen).max();
        let summary = match (had_coverage, ever) {
            (false, _) => format!(
                "{} is in the plan; nothing that could see it has been collected, so there is no evidence either way",
                record.ip
            ),
            (true, None) => format!(
                "{} is in the plan and nothing has ever answered on it",
                record.ip
            ),
            // When it was is in `last_seen`, for a reader to say the way it
            // says every other time.
            (true, Some(_)) => format!(
                "{} is in the plan and was last seen longer ago than the {} days a sighting counts for",
                record.ip, settings.arp_stale_days
            ),
        };
        if report.unobserved.len() >= MAX_ROWS {
            continue;
        }
        report.unobserved.push(Unobserved {
            ip: record.ip.clone(),
            scope: record.scope.clone(),
            prefix_id: record.prefix_id.clone(),
            prefix: entry.map(|entry| entry.prefix.cidr.clone()),
            hostname: record.hostname.clone(),
            status: record.status,
            documented_at: record.updated_at,
            last_seen: ever,
            had_coverage,
            summary,
        });
    }

    // ---- prefixes
    for entry in entries.iter().filter(|entry| in_site(entry)) {
        if entry.prefix.source == Source::Discovered {
            let from: Vec<String> = entry
                .prefix
                .discovered_from
                .iter()
                .map(|sighting| format!("{} ({})", sighting.device, sighting.interface))
                .collect();
            report.prefixes_not_documented.push(PrefixNote {
                id: entry.prefix.id.clone(),
                cidr: entry.prefix.cidr.clone(),
                site: entry.prefix.site.clone(),
                detail: if from.is_empty() {
                    format!(
                        "{} was discovered; nobody has documented it",
                        entry.prefix.cidr
                    )
                } else {
                    format!(
                        "{} exists because an address was seen on {}; nobody has documented it",
                        entry.prefix.cidr,
                        from.join(", ")
                    )
                },
            });
            continue;
        }
        let counts = db::counts_in(app.store(), &entry.scope, &entry.net, floor)?;
        if counts.observed == 0 {
            report.prefixes_without_evidence.push(PrefixNote {
                id: entry.prefix.id.clone(),
                cidr: entry.prefix.cidr.clone(),
                site: entry.prefix.site.clone(),
                detail: format!(
                    "{} is documented and nothing has ever been seen in it",
                    entry.prefix.cidr
                ),
            });
        }
    }

    for (name, length) in [
        ("undocumented", report.undocumented.len()),
        ("unobserved", report.unobserved.len()),
        ("mismatches", report.mismatches.len()),
        ("mask_mismatches", report.mask_mismatches.len()),
    ] {
        if length >= MAX_ROWS {
            report.truncated.push(name.to_string());
        }
    }
    Ok(report)
}

// ------------------------------------------------------------------ learn

#[derive(Clone, Debug, Serialize)]
pub struct LearnPrefix {
    pub cidr: String,
    pub site: Option<String>,
    pub from: Vec<Sighting>,
    /// `create` or `exists`.
    pub action: String,
    pub id: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LearnAddress {
    pub ip: String,
    pub scope: String,
    pub prefix: Option<String>,
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub kind: ObservationKind,
    pub mac: Option<String>,
    pub collected_at: i64,
    /// `create`, `exists` (a record is already there) or `skip`.
    pub action: String,
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LearnVlan {
    pub vid: u16,
    pub name: String,
    pub site: Option<String>,
    pub devices: Vec<String>,
    pub action: String,
}

#[derive(Debug, Serialize)]
pub struct LearnPlan {
    /// True when nothing was written, which is the default.
    pub dry_run: bool,
    pub prefixes: Vec<LearnPrefix>,
    pub addresses: Vec<LearnAddress>,
    pub vlans: Vec<LearnVlan>,
    /// How many records were actually written. **Zero in a dry run**, which
    /// is what `dry_run` is: see `to_create_*` for what it would do.
    pub created_prefixes: u32,
    pub created_addresses: u32,
    pub created_vlans: u32,
    /// How many rows below have `action: "create"` — what a dry run *would*
    /// write, and what a real run did.
    ///
    /// Without these a preview reported "0 blocks, 0 addresses, 0 VLANs"
    /// above a list of thirty-three rows each saying `create`, which reads as
    /// "there is nothing to do" about the opposite. Every caller had to count
    /// the rows itself to find out what it was being asked to approve.
    pub to_create_prefixes: u32,
    pub to_create_addresses: u32,
    pub to_create_vlans: u32,
    /// What the plan was built from.
    pub coverage: Coverage,
    pub notes: Vec<String>,
}

fn count_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Import what is already on the network as records: one call that shows what
/// it would create, and only writes when asked twice.
pub fn learn(
    app: &App,
    settings: &Settings,
    device_ids: &[String],
    dry_run: bool,
    include_arp: bool,
) -> AppResult<LearnPlan> {
    alone(app, || {
        learn_alone(app, settings, device_ids, dry_run, include_arp)
    })
}

fn learn_alone(
    app: &App,
    settings: &Settings,
    device_ids: &[String],
    dry_run: bool,
    include_arp: bool,
) -> AppResult<LearnPlan> {
    let clock = clock::look(app)?;
    let now = clock.present();
    let floor = prefixes::arp_floor(settings, clock.ageing());
    let harvest = collected::harvest(app, device_ids)?;
    let coverage_rows = harvest.coverage.clone();
    let mut plan = LearnPlan {
        dry_run,
        prefixes: Vec::new(),
        addresses: Vec::new(),
        vlans: Vec::new(),
        created_prefixes: 0,
        to_create_prefixes: 0,
        to_create_addresses: 0,
        to_create_vlans: 0,
        created_addresses: 0,
        created_vlans: 0,
        coverage: Coverage {
            devices_total: u32::try_from(coverage_rows.len()).unwrap_or(u32::MAX),
            devices_with_addresses: u32::try_from(
                coverage_rows
                    .iter()
                    .filter(|row| row.addresses_configured > 0)
                    .count(),
            )
            .unwrap_or(u32::MAX),
            devices_never_collected: u32::try_from(
                coverage_rows
                    .iter()
                    .filter(|row| row.interfaces_at.is_none())
                    .count(),
            )
            .unwrap_or(u32::MAX),
            oldest_collection: coverage_rows.iter().filter_map(|row| row.interfaces_at).min(),
            newest_collection: coverage_rows.iter().filter_map(|row| row.interfaces_at).max(),
            devices: coverage_rows,
        },
        notes: vec![
            "A record created here says where it came from; it does not become the truth about the device.".to_string(),
            "Existing records are never overwritten.".to_string(),
        ],
    };
    if !include_arp {
        plan.notes.push(
            "ARP sightings were left out: they are hosts that answered once, not addresses anybody has assigned.".to_string(),
        );
    }

    // ---- prefixes
    for candidate in discover_prefixes(app, &harvest)? {
        let existing = candidate.existing.clone();
        let mut row = LearnPrefix {
            cidr: candidate.cidr.clone(),
            site: candidate.site.clone(),
            from: candidate.from.clone(),
            action: if existing.is_some() {
                "exists"
            } else {
                "create"
            }
            .to_string(),
            id: existing.clone(),
        };
        if existing.is_none() && !dry_run {
            let prefix = Prefix {
                id: db::new_id(),
                cidr: candidate.cidr.clone(),
                site: candidate.site.clone(),
                source: Source::Discovered,
                discovered_from: candidate.from.clone(),
                created_at: now,
                updated_at: now,
                ..Prefix::default()
            };
            app.store().put(db::PREFIXES, &prefix.id, &prefix)?;
            row.id = Some(prefix.id);
            plan.created_prefixes += 1;
        }
        plan.prefixes.push(row);
    }

    let entries = prefixes::load(app)?;

    // ---- addresses
    let mut sightings: Vec<&Observation> = harvest.interfaces.iter().collect();
    if include_arp {
        sightings.extend(
            harvest
                .arp
                .iter()
                .filter(|observation| observation.last_seen >= floor),
        );
    }
    let mut records: Vec<AddressRecord> = Vec::new();
    for observation in sightings {
        let Ok(address) = net::addr(&observation.ip) else {
            continue;
        };
        let entry = prefixes::containing(&entries, &observation.scope, &address);
        let existing = db::record(app.store(), &observation.scope, &address.text)?;
        let mut row = LearnAddress {
            ip: address.text.clone(),
            scope: observation.scope.clone(),
            prefix: entry.map(|entry| entry.prefix.cidr.clone()),
            device_id: observation.device_id.clone(),
            device: observation.device.clone(),
            interface: observation.interface.clone(),
            kind: observation.kind,
            mac: observation.mac.clone(),
            collected_at: observation.collected_at,
            action: "create".to_string(),
            reason: None,
        };
        if existing.is_some() {
            row.action = "exists".to_string();
            row.reason = Some("a record for this address is already there".to_string());
        } else if records
            .iter()
            .any(|record| record.ip == address.text && record.scope == observation.scope)
        {
            row.action = "skip".to_string();
            row.reason = Some("another device in this run reported the same address".to_string());
        } else {
            records.push(AddressRecord {
                ip: address.text.clone(),
                scope: observation.scope.clone(),
                prefix_id: entry.map(|entry| entry.prefix.id.clone()),
                // An interface that is shut down has the address and does
                // not use it.
                status: if observation.is_silent() {
                    Status::Reserved
                } else {
                    Status::Active
                },
                hostname: String::new(),
                // The epoch used to be in here, and this one is *stored*:
                // a record's description would have carried
                // "collected at 1794614077077" for as long as the record
                // lived. The record has `first_seen` and `last_seen` of its
                // own, which is where a time belongs.
                description: format!("learned from {}", observation.place()),
                device_id: Some(observation.device_id.clone()),
                interface: Some(observation.interface.clone()),
                mac: observation.mac.clone(),
                tags: vec!["learned".to_string()],
                created_at: now,
                updated_at: now,
            });
        }
        plan.addresses.push(row);
    }
    if !dry_run && !records.is_empty() {
        db::put_records(app.store(), &records)?;
        plan.created_addresses = u32::try_from(records.len()).unwrap_or(u32::MAX);
    }

    // ---- VLANs
    let documented: Vec<VlanRecord> = app.store().list(db::VLANS)?;
    let sightings = collected::vlan_sightings(app)?;
    let mut by_vlan: BTreeMap<(String, u16), Vec<&collected::VlanSighting>> = BTreeMap::new();
    for sighting in &sightings {
        if !device_ids.is_empty() && !device_ids.contains(&sighting.device.id) {
            continue;
        }
        by_vlan
            .entry((sighting.device.scope.clone(), sighting.vid))
            .or_default()
            .push(sighting);
    }
    for ((scope, vid), group) in by_vlan {
        let site = group
            .first()
            .map(|sighting| {
                if scope.is_empty() {
                    sighting.device.site.clone()
                } else {
                    scope.clone()
                }
            })
            .filter(|site| !site.is_empty());
        let exists = documented
            .iter()
            .any(|record| record.vid == vid && record.site == site);
        let name = group
            .iter()
            .map(|sighting| sighting.name.clone())
            .find(|name| !name.is_empty())
            .unwrap_or_default();
        let mut row = LearnVlan {
            vid,
            name: name.clone(),
            site: site.clone(),
            devices: group
                .iter()
                .map(|sighting| sighting.device.name.clone())
                .collect(),
            action: if exists { "exists" } else { "create" }.to_string(),
        };
        if !exists && !dry_run {
            let record = VlanRecord {
                id: db::new_id(),
                vid,
                name,
                site: site.clone(),
                description: String::new(),
                prefix_ids: Vec::new(),
                source: Source::Discovered,
                created_at: now,
                updated_at: now,
            };
            app.store().put(db::VLANS, &record.id, &record)?;
            plan.created_vlans += 1;
            row.action = "create".to_string();
        }
        plan.vlans.push(row);
    }

    // Counted from the rows, so the figure and the list can never disagree.
    let creating = |action: &str| action == "create";
    plan.to_create_prefixes = count_of(
        plan.prefixes
            .iter()
            .filter(|row| creating(&row.action))
            .count(),
    );
    plan.to_create_addresses = count_of(
        plan.addresses
            .iter()
            .filter(|row| creating(&row.action))
            .count(),
    );
    plan.to_create_vlans = count_of(
        plan.vlans
            .iter()
            .filter(|row| creating(&row.action))
            .count(),
    );
    Ok(plan)
}
