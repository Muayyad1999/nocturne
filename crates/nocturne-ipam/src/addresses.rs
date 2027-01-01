//! Addresses: the record, the evidence, and the two held apart.
//!
//! [`compose`] is the one place where a record and the sightings of the same
//! address are put into a single row for display. It never lets one stand in
//! for the other: `documented` and `observed` say which halves exist,
//! `observations` carries the evidence with its device, interface and
//! collection time, and where the two disagree the row says so instead of
//! picking a winner.

use std::collections::BTreeMap;

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult, inventory};
use serde_json::json;

use crate::dhcp::Servers;
use crate::holders::Span;
use crate::model::{
    Address, AddressRecord, AddressSource, DhcpServed, Disagreement, FreeRange, Holder,
    Observation, ObservationKind, Settings, Status, Taken,
};
use crate::net::{self, Addr, Net};
use crate::prefixes::{self, Entry};
use crate::taken::{self, Claims, Missing};
use crate::{clock, conflicts, db, dhcp};

/// The most we will hand out in one `ipam.next_address` call.
const MAX_NEXT: usize = 1024;

/// The sighting that gets to fill in the identity fields when there is no
/// record: an address configured on an interface beats one that merely
/// answered, and among those the holder that was heard from last. An interface
/// that is shut down holds nothing against somebody who answers.
fn strongest(observations: &[Observation]) -> Option<&Observation> {
    observations.iter().max_by_key(|observation| {
        let configured = observation.kind == ObservationKind::Interface;
        (
            configured && !observation.is_silent(),
            observation.current && !observation.is_silent(),
            observation.heard_at(),
            configured,
            observation.collected_at,
        )
    })
}

/// What is known about an address besides its record and its sightings. It is
/// decided by those who can see more than one address.
#[derive(Clone, Debug, Default)]
pub struct Besides {
    /// Everybody who has it, when that is more than one ([`crate::conflicts`]).
    pub holders: Vec<Holder>,
    /// Its record claims a block it is not in.
    pub misfiled: bool,
    /// Why it is spoken for although nothing may answer ([`crate::taken`]).
    pub taken: Vec<Taken>,
    /// It is in a range that is handed out, by the plan of its block or by a
    /// server's configuration ([`crate::dhcp`]).
    pub handed_out: bool,
}

/// One row for one address.
pub fn compose(
    address: &Addr,
    scope: &str,
    record: Option<&AddressRecord>,
    observations: &[Observation],
    prefix: Option<&Entry>,
    besides: Besides,
) -> Address {
    let observed = !observations.is_empty();
    // Configured on nothing but interfaces that are shut down, it is not in
    // use: it is waiting for one of them to come up.
    let in_use = observations
        .iter()
        .any(|observation| !observation.is_silent());
    let best = strongest(observations);
    // The two times are those of the holder this row shows. An address that
    // was somebody else's until this morning has not been *theirs* since March.
    let of_the_holder = |observation: &&Observation| {
        best.is_some_and(|best| match (&best.mac, &observation.mac) {
            (Some(shown), Some(other)) => db::same_mac(shown, other),
            _ => true,
        })
    };
    let shown = || observations.iter().filter(of_the_holder);
    let first_seen = shown().map(|observation| observation.first_seen).min();
    let last_seen = shown().map(|observation| observation.last_seen).max();

    let status = if besides.misfiled || !besides.holders.is_empty() {
        Status::Conflict
    } else if let Some(record) = record {
        record.status
    } else if in_use {
        if besides.handed_out {
            Status::Dhcp
        } else {
            Status::Active
        }
    } else if observed || !besides.taken.is_empty() {
        Status::Taken
    } else {
        // Nothing documented it, nothing has answered on it and nothing is
        // configured with it.
        Status::Free
    };

    let source = match (record, best) {
        (Some(_), _) => AddressSource::Manual,
        (None, Some(observation)) => match observation.kind {
            ObservationKind::Interface => AddressSource::Interface,
            ObservationKind::Arp => AddressSource::Arp,
        },
        // Nothing at all: the row exists because it is part of a block's grid.
        (None, None) => AddressSource::Manual,
    };

    let mut disagreements = Vec::new();
    if let Some(record) = record {
        for observation in observations {
            if let Some(documented) = &record.device_id
                && observation.kind == ObservationKind::Interface
                && documented != &observation.device_id
            {
                disagreements.push(Disagreement {
                    field: "device".into(),
                    documented: documented.clone(),
                    observed: observation.device_id.clone(),
                    documented_name: None,
                    observed_name: Some(observation.device.clone()),
                    device_id: observation.device_id.clone(),
                    device: observation.device.clone(),
                    interface: observation.interface.clone(),
                    collected_at: observation.collected_at,
                });
            } else if let Some(documented) = &record.interface
                && observation.kind == ObservationKind::Interface
                && record.device_id.as_deref() == Some(observation.device_id.as_str())
                && !documented.eq_ignore_ascii_case(&observation.interface)
            {
                disagreements.push(Disagreement {
                    field: "interface".into(),
                    documented: documented.clone(),
                    observed: observation.interface.clone(),
                    documented_name: None,
                    observed_name: None,
                    device_id: observation.device_id.clone(),
                    device: observation.device.clone(),
                    interface: observation.interface.clone(),
                    collected_at: observation.collected_at,
                });
            }
            if let (Some(documented), Some(seen)) = (&record.mac, &observation.mac)
                && !db::same_mac(documented, seen)
            {
                disagreements.push(Disagreement {
                    field: "mac".into(),
                    documented: documented.clone(),
                    observed: seen.clone(),
                    documented_name: None,
                    observed_name: None,
                    device_id: observation.device_id.clone(),
                    device: observation.device.clone(),
                    interface: observation.interface.clone(),
                    collected_at: observation.collected_at,
                });
            }
        }
    }

    Address {
        ip: address.text.clone(),
        scope: scope.to_string(),
        prefix_id: record
            .and_then(|record| record.prefix_id.clone())
            .or_else(|| prefix.map(|entry| entry.prefix.id.clone())),
        status,
        hostname: record
            .map(|record| record.hostname.clone())
            .filter(|hostname| !hostname.is_empty()),
        description: record
            .map(|record| record.description.clone())
            .filter(|description| !description.is_empty()),
        device_id: record
            .and_then(|record| record.device_id.clone())
            .or_else(|| best.map(|observation| observation.device_id.clone())),
        interface: record
            .and_then(|record| record.interface.clone())
            .or_else(|| best.map(|observation| observation.interface.clone())),
        mac: record
            .and_then(|record| record.mac.clone())
            .or_else(|| best.and_then(|observation| observation.mac.clone())),
        vendor: best.and_then(|observation| observation.vendor.clone()),
        source,
        first_seen,
        last_seen,
        documented_at: record.map(|record| record.updated_at),
        tags: record.map(|record| record.tags.clone()).unwrap_or_default(),
        documented: record.is_some(),
        observed,
        observations: observations.to_vec(),
        disagreements,
        holders: besides.holders,
        taken: besides.taken,
    }
}

/// Put the names beside the ids of the devices a record and the network
/// disagree about. [`compose`] has no inventory to ask.
pub fn name_devices(app: &App, rows: &mut [Address]) {
    let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
    for disagreement in rows
        .iter_mut()
        .flat_map(|row| &mut row.disagreements)
        .filter(|disagreement| disagreement.field == "device")
    {
        disagreement.documented_name = names
            .entry(disagreement.documented.clone())
            .or_insert_with(|| {
                inventory::get(app, &disagreement.documented)
                    .ok()
                    .map(|device| device.name)
            })
            .clone();
    }
}

/// An ARP sighting too old to count as occupancy any more.
fn is_too_old(observation: &Observation, floor: i64) -> bool {
    observation.kind == ObservationKind::Arp && observation.last_seen < floor
}

/// The rows of some addresses, whatever is known about each. The records and
/// the sightings are fetched for all of them in two queries.
pub fn rows_of(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    keys: &[(String, String)],
) -> AppResult<Vec<Address>> {
    let store = app.store();
    let records = db::records_of(store, keys)?;
    let mut observations = db::observations_of(store, keys)?;
    let floor = prefixes::arp_floor(settings, clock::ageing(app)?);
    let mut rows = Vec::with_capacity(keys.len());
    for key in keys {
        let (scope, ip) = key;
        let address = net::addr(ip)?;
        let record = records.get(key);
        let mut evidence = observations.remove(key).unwrap_or_default();
        evidence.retain(|observation| !is_too_old(observation, floor));
        let around = entries
            .iter()
            .filter(|entry| entry.scope == *scope && entry.net.contains_addr(&address));
        let claims = Claims::on(store, scope, &address)?.planned(around);
        let disputes = conflicts::disputes(app, settings, Span::One(scope, &address))?;
        let home = prefixes::containing(entries, scope, &address);
        let servers = Servers::load(store, scope, Some(&address.alone()))?;
        let besides = Besides {
            holders: match disputes.get(scope, ip) {
                Some(dispute) => conflicts::holders_of(store, dispute)?,
                None => Vec::new(),
            },
            misfiled: record.is_some_and(|record| conflicts::is_misfiled(entries, record)),
            taken: claims.of(&address),
            handed_out: dhcp::is_handed_out(home, &servers, &address),
        };
        rows.push(compose(&address, scope, record, &evidence, home, besides));
    }
    name_devices(app, &mut rows);
    Ok(rows)
}

/// The row of one address, whatever is known about it.
pub fn row_of(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    scope: &str,
    address: &Addr,
) -> AppResult<Address> {
    let keys = [(scope.to_string(), address.text.clone())];
    rows_of(app, settings, entries, &keys)?
        .pop()
        .ok_or_else(|| AppError::internal(format!("no row for {}", address.text)))
}

/// Every address of a prefix: the records, the sightings, and — for a block
/// small enough — the addresses with neither, so the classic grid can be
/// drawn. A larger block lists only what is known.
pub fn in_prefix(
    app: &App,
    settings: &Settings,
    entry: &Entry,
    entries: &[Entry],
    claims: &Claims,
) -> AppResult<Vec<Address>> {
    let store = app.store();
    let scope = entry.scope.as_str();
    let records = db::records_in(store, scope, &entry.net)?;
    let observations = db::observations_in(store, scope, &entry.net)?;
    let disputes = conflicts::disputes(app, settings, Span::Block(scope, &entry.net))?;
    let floor = prefixes::arp_floor(settings, clock::ageing(app)?);
    // The prefixes inside this one, so that a row's DHCP range and prefix id
    // come from the most specific block without walking the whole tree per
    // address: a /16 grid would otherwise be a quarter of a million compares.
    let inside: Vec<&Entry> = prefixes::inside(entries, entry)
        .filter(|candidate| candidate.prefix.id != entry.prefix.id)
        .collect();
    let by_id: std::collections::HashMap<&str, &Entry> = entries
        .iter()
        .map(|entry| (entry.prefix.id.as_str(), entry))
        .collect();
    let most_specific = |address: &Addr| -> Option<&Entry> {
        inside
            .iter()
            .filter(|candidate| candidate.net.contains_addr(address))
            .max_by_key(|candidate| candidate.net.len)
            .copied()
            .or(Some(entry))
    };

    let servers = Servers::load(store, scope, Some(&entry.net))?;
    let mut by_ip: BTreeMap<u128, (Option<AddressRecord>, Vec<Observation>)> = BTreeMap::new();
    for record in records {
        let value = net::addr(&record.ip)?.value;
        by_ip.entry(value).or_default().0 = Some(record);
    }
    for observation in observations {
        if is_too_old(&observation, floor) {
            continue;
        }
        let value = net::addr(&observation.ip)?.value;
        by_ip.entry(value).or_default().1.push(observation);
    }

    // The grid: a block with no more addresses than the setting allows is
    // listed in full, so that "nothing here" is visible as rows rather than
    // as a gap. What has a record or a sighting outside the host range (a
    // record on the network address, say) is listed as well.
    if entry.net.total() <= u64::from(settings.grid_max_addresses) {
        let (first, last) = entry.net.host_range();
        for value in first..=last {
            by_ip.entry(value).or_default();
        }
    } else {
        // Too large for that, the block lists what is known about it, and an
        // address that is taken is known. A pool of them is one line of the
        // block's own list, not ten thousand rows.
        for (from, to) in taken::inside(&claims.joined(entry.net.family), &entry.net) {
            if to - from < 16 {
                for value in from..=to {
                    by_ip.entry(value).or_default();
                }
            }
        }
    }
    let mut rows: Vec<Address> = Vec::with_capacity(by_ip.len());
    for (value, (record, observations)) in by_ip {
        let address = Addr::new(entry.net.family, value);
        let home = most_specific(&address);
        let besides = Besides {
            holders: match disputes.get(scope, &address.text) {
                Some(dispute) => conflicts::holders_of(store, dispute)?,
                None => Vec::new(),
            },
            // One that names no block is in this one, which is as it should be.
            misfiled: record
                .as_ref()
                .and_then(|record| by_id.get(record.prefix_id.as_deref()?))
                .is_some_and(|claimed| !claimed.net.contains_addr(&address)),
            taken: claims.of(&address),
            handed_out: dhcp::is_handed_out(home, &servers, &address),
        };
        rows.push(compose(
            &address,
            scope,
            record.as_ref(),
            &observations,
            home,
            besides,
        ));
    }
    name_devices(app, &mut rows);
    Ok(rows)
}

/// The addresses of a block that something claims — a record or a sighting —
/// as numbers, for the free-space arithmetic.
pub fn occupied_values(
    app: &App,
    settings: &Settings,
    scope: &str,
    block: &Net,
) -> AppResult<Vec<u128>> {
    let floor = prefixes::arp_floor(settings, clock::ageing(app)?);
    let mut values = Vec::new();
    for record in db::records_in(app.store(), scope, block)? {
        values.push(net::addr(&record.ip)?.value);
    }
    for observation in db::observations_in(app.store(), scope, block)? {
        if is_too_old(&observation, floor) {
            continue;
        }
        values.push(net::addr(&observation.ip)?.value);
    }
    values.sort_unstable();
    values.dedup();
    Ok(values)
}

/// The same, read off rows that have already been composed.
pub fn occupied_in(rows: &[Address]) -> Vec<u128> {
    let mut values: Vec<u128> = rows
        .iter()
        .filter(|row| row.documented || row.observed)
        .filter_map(|row| net::addr(&row.ip).ok().map(|address| address.value))
        .collect();
    values.sort_unstable();
    values.dedup();
    values
}

// ------------------------------------------------------------ next free

/// Why an address was passed over. Saying this is the difference between
/// "here is a free address" and "here is a free address, and here is what I
/// knew when I said so".
#[derive(Debug, Default, serde::Serialize)]
pub struct Skipped {
    pub network: u32,
    pub broadcast: u32,
    /// The Subnet-Router anycast address of an IPv6 subnet.
    pub anycast: u32,
    pub gateway: u32,
    pub dhcp_range: u32,
    pub documented: u32,
    pub seen_on_an_interface: u32,
    pub seen_in_arp: u32,
    /// Spoken for by a stored configuration: a shared address, a pool, an
    /// interface that is shut down. `taken` of the answer says by which.
    pub taken: u32,
    /// Free, and too few of them side by side.
    pub too_few_together: u32,
    pub asked_to_skip: u32,
}

#[derive(Debug, serde::Serialize)]
pub struct NextAddresses {
    pub prefix_id: String,
    pub cidr: String,
    pub addresses: Vec<String>,
    /// Fewer than asked for, because the block ran out.
    pub exhausted: bool,
    pub skipped: Skipped,
    /// What is spoken for in this block without answering, and why.
    pub taken: Vec<Taken>,
    /// When the addresses were to be side by side and no gap is wide enough:
    /// the widest there is.
    pub widest: Option<FreeRange>,
    /// The devices of this block whose configuration could not be taken into
    /// account. What they share or hand out is not known, and a free address
    /// may be one of those.
    pub not_read: Vec<Missing>,
    /// What is handed out in this block by DHCP, by the plan and by the stored
    /// configurations. None of it is offered: a fixed address in there would
    /// be given to somebody else one day.
    pub handed_out: Vec<FreeRange>,
    /// The networks in this block a router hands out addresses in without it
    /// being known which. A free address may be one of them.
    pub dhcp_not_read: Vec<DhcpServed>,
    /// What the answer rests on: an address nothing has answered on is not
    /// known to be free, it is known not to have been seen.
    ///
    /// A sentence, with no timestamp in it. It used to end "last collected at
    /// 1794614077077", which is a machine's way of saying a time and left
    /// every reader to turn it back into one — the IPAM screen had to find
    /// the digits and rewrite them. The time is [`Self::seen_until`] instead,
    /// where a reader can render it however it renders every other time.
    pub basis: String,
    /// When the newest sighting in this block was collected, if there is one.
    /// `None` means nothing has ever been seen in it, which is the one case
    /// where `basis` has no time to report.
    pub seen_until: Option<i64>,
}

/// What to look for.
#[derive(Clone, Copy, Debug)]
pub struct Wanted {
    pub count: usize,
    /// Leave this many addresses alone at the start of the block.
    pub skip_first: u64,
    /// All of them in one gap: `.20` to `.23`, not `.20`, `.22`, `.31`, `.40`.
    pub together: bool,
}

/// The devices with an interface in a block: the ones whose configuration has
/// a say in it.
pub fn devices_in(app: &App, entry: &Entry) -> AppResult<Vec<(String, String)>> {
    let mut devices: Vec<(String, String)> =
        db::interfaces_in(app.store(), &entry.scope, &entry.net, 500)?
            .into_iter()
            .map(|observation| (observation.device_id, observation.device))
            .collect();
    devices.sort_by(|a, b| (&a.1, &a.0).cmp(&(&b.1, &b.0)));
    devices.dedup();
    Ok(devices)
}

pub fn next_free(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    entry: &Entry,
    wanted: Wanted,
) -> AppResult<NextAddresses> {
    let count = wanted.count.clamp(1, MAX_NEXT);
    let floor = prefixes::arp_floor(settings, clock::ageing(app)?);
    let store = app.store();
    let scope = entry.scope.as_str();
    let block = &entry.net;

    let mut skipped = Skipped::default();
    // What is claimed, as a sorted list of numbers with why.
    let mut claimed: BTreeMap<u128, &'static str> = BTreeMap::new();
    for record in db::records_in(store, scope, block)? {
        claimed.insert(net::addr(&record.ip)?.value, "documented");
    }
    let observations = db::observations_in(store, scope, block)?;
    for observation in &observations {
        // An interface that is shut down is one of the claims below.
        if is_too_old(observation, floor) || observation.is_silent() {
            continue;
        }
        let value = net::addr(&observation.ip)?.value;
        let why = match observation.kind {
            ObservationKind::Interface => "interface",
            ObservationKind::Arp => "arp",
        };
        // A documented address stays "documented" however it was also seen;
        // between sightings, an address configured on an interface outranks
        // one that merely answered.
        match claimed.get(&value) {
            None => {
                claimed.insert(value, why);
            }
            Some(&"arp") if observation.kind == ObservationKind::Interface => {
                claimed.insert(value, why);
            }
            Some(_) => {}
        }
    }
    // The gateways and DHCP ranges of the blocks inside this one hold for
    // their addresses whichever block is asked.
    let mut runs: Vec<(u128, u128, &'static str)> = Vec::new();
    for inner in prefixes::inside(entries, entry) {
        if let Some(gateway) = &inner.prefix.gateway {
            claimed.insert(net::addr(gateway)?.value, "gateway");
        }
    }
    let servers = Servers::load(store, scope, Some(block))?;
    let handed = dhcp::handed_out(entries, entry, &servers);
    runs.extend(handed.iter().map(|(from, to)| (*from, *to, "dhcp")));
    let claims = Claims::in_block(store, scope, block)?;
    for (from, to) in taken::inside(&claims.joined(block.family), block) {
        runs.push((from, to, "taken"));
    }
    runs.sort_unstable();

    let (first, last) = block.host_range();
    skipped.asked_to_skip = u32::try_from(wanted.skip_first).unwrap_or(u32::MAX);
    if block.family == 4 && block.len <= 30 {
        skipped.network = 1;
        skipped.broadcast = 1;
    }
    if block.family == 6 && block.len < 128 {
        skipped.anycast = 1;
    }

    let mut found: Vec<u128> = Vec::new();
    // The gap being walked through, when they have to be together.
    let mut gap: Vec<u128> = Vec::new();
    let mut widest: Option<(u128, u128)> = None;
    let mut next = first
        .checked_add(u128::from(wanted.skip_first))
        .filter(|start| *start <= last);
    while let Some(value) = next {
        if found.len() >= count || value > last {
            break;
        }
        let run = runs
            .iter()
            .find(|(from, to, _)| *from <= value && value <= *to);
        let mut upto = value;
        let blocked = match (claimed.get(&value), run) {
            // The address itself says more than the run it is in.
            (Some(why), _) => {
                match *why {
                    "documented" => skipped.documented += 1,
                    "interface" => skipped.seen_on_an_interface += 1,
                    "arp" => skipped.seen_in_arp += 1,
                    _ => skipped.gateway += 1,
                }
                true
            }
            (None, Some((_, to, why))) => {
                // Up to the end of the run, or to the next address in it that
                // has something to say of its own.
                let end = claimed
                    .range(value..=(*to).min(last))
                    .next()
                    .map_or((*to).min(last), |(at, _)| at - 1);
                let size = u32::try_from(end - value + 1).unwrap_or(u32::MAX);
                match *why {
                    "dhcp" => skipped.dhcp_range = skipped.dhcp_range.saturating_add(size),
                    _ => skipped.taken = skipped.taken.saturating_add(size),
                }
                upto = end;
                true
            }
            (None, None) => false,
        };
        if wanted.together {
            if blocked {
                skipped.too_few_together += count_of(gap.len());
                gap.clear();
            } else {
                gap.push(value);
                let size = |(from, to): (u128, u128)| to - from;
                let here = (gap[0], value);
                if widest.is_none_or(|before| size(here) > size(before)) {
                    widest = Some(here);
                }
                if gap.len() >= count {
                    found = std::mem::take(&mut gap);
                }
            }
        } else if !blocked {
            found.push(value);
        }
        next = upto.checked_add(1);
    }
    skipped.too_few_together += count_of(gap.len());
    Ok(NextAddresses {
        prefix_id: entry.prefix.id.clone(),
        cidr: block.cidr(),
        exhausted: found.len() < count,
        widest: widest
            .filter(|_| found.is_empty())
            .map(|(from, to)| prefixes::range_of(block.family, from, to)),
        addresses: found
            .into_iter()
            .map(|value| net::text_of(block.family, value))
            .collect(),
        skipped,
        taken: claims.list(),
        not_read: taken::missing(app, &devices_in(app, entry)?)?,
        handed_out: handed
            .into_iter()
            .map(|(from, to)| prefixes::range_of(block.family, from, to))
            .collect(),
        dhcp_not_read: servers.unknown(),
        basis: basis_text(&observations, floor),
        seen_until: observations
            .iter()
            .map(|observation| observation.collected_at)
            .max(),
    })
}

fn count_of(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn basis_text(observations: &[Observation], floor: i64) -> String {
    let fresh = observations
        .iter()
        .filter(|observation| !is_too_old(observation, floor))
        .count();
    match fresh {
        0 => "nothing has ever been seen in this prefix: these addresses are not documented, which is not the same as known to be free".to_string(),
        1 => "one sighting in this prefix; an address nothing has answered on is not known to be free".to_string(),
        count => format!(
            "{count} sightings in this prefix; an address nothing has answered on is not known to be free"
        ),
    }
}

// ----------------------------------------------------------- save / delete

#[derive(Clone, Debug, Default, serde::Deserialize)]
pub struct AddressInput {
    pub ip: Option<String>,
    pub prefix_id: Option<String>,
    pub status: Option<Status>,
    pub hostname: Option<String>,
    pub description: Option<String>,
    pub device_id: Option<String>,
    pub interface: Option<String>,
    pub mac: Option<String>,
    pub tags: Option<Vec<String>>,
    /// `""` (production) or `lab:<lab id>`; taken from the prefix when left out.
    pub scope: Option<String>,
}

#[derive(Debug, serde::Serialize)]
pub struct SavedAddress {
    pub address: Address,
    pub created: bool,
    pub warnings: Vec<String>,
}

/// Write an address record. This is the only way a record is created: no
/// sync, no import of collected data, nothing automatic.
pub fn save(app: &App, settings: &Settings, input: AddressInput) -> AppResult<SavedAddress> {
    let ip = input
        .ip
        .clone()
        .ok_or_else(|| AppError::invalid("an address record needs an address"))?;
    let address = net::addr(&ip)?;
    let entries = prefixes::load(app)?;

    let mut warnings = Vec::new();
    let (scope, prefix_id) = match &input.prefix_id {
        Some(id) if !id.is_empty() => {
            let entry = prefixes::find(&entries, id)?;
            if !entry.net.contains_addr(&address) {
                return Err(AppError::invalid(format!(
                    "{} is not inside {} ({})",
                    address.text,
                    entry.net.cidr(),
                    match prefixes::containing(&entries, &entry.scope, &address) {
                        Some(other) => format!("it is inside {}", other.net.cidr()),
                        None => "no prefix on record contains it".to_string(),
                    }
                )));
            }
            if !entry.net.is_usable_host(address.value) {
                warnings.push(format!(
                    "{} is the network, broadcast or anycast address of {}",
                    address.text,
                    entry.net.cidr()
                ));
            }
            (entry.scope.clone(), Some(id.clone()))
        }
        _ => {
            let scope = input.scope.clone().unwrap_or_default();
            match prefixes::containing(&entries, &scope, &address) {
                Some(entry) => (scope, Some(entry.prefix.id.clone())),
                None => {
                    warnings.push(format!(
                        "no prefix on record contains {}: the address is kept, unfiled",
                        address.text
                    ));
                    (scope, None)
                }
            }
        }
    };

    let existing = db::record(app.store(), &scope, &address.text)?;
    let created = existing.is_none();
    let mut record = existing.unwrap_or_else(|| AddressRecord {
        ip: address.text.clone(),
        scope: scope.clone(),
        created_at: now_ms(),
        ..AddressRecord::default()
    });
    record.prefix_id = prefix_id;
    if let Some(status) = input.status {
        if matches!(status, Status::Free | Status::Conflict | Status::Taken) {
            return Err(AppError::invalid(
                "a record can be `active`, `reserved` or `dhcp`: `free` is the absence of one, and `conflict` and `taken` are findings",
            )
            .with_details(json!({"field": "status"})));
        }
        record.status = status;
    }
    if let Some(hostname) = input.hostname {
        record.hostname = hostname.trim().to_string();
    }
    if let Some(description) = input.description {
        record.description = description;
    }
    if let Some(device_id) = input
        .device_id
        .filter(|id| record.device_id.as_ref() != Some(id))
    {
        // A record may outlive its device; it cannot be given one there is not.
        if !device_id.is_empty() && inventory::get(app, &device_id).is_err() {
            return Err(AppError::invalid(
                "the device this address is to belong to is not in the inventory",
            )
            .with_details(json!({"field": "device_id"})));
        }
        record.device_id = (!device_id.is_empty()).then_some(device_id);
    }
    if let Some(interface) = input.interface {
        record.interface = (!interface.trim().is_empty()).then(|| interface.trim().to_string());
    }
    if let Some(mac) = input.mac {
        record.mac = match mac.trim() {
            "" => None,
            text => Some(
                nocturne_tools::mac::info(text)
                    .map(|info| info.colon)
                    .map_err(|err| net::tool_error(err).with_details(json!({"field": "mac"})))?,
            ),
        };
    }
    if let Some(tags) = input.tags {
        record.tags = tags;
    }
    record.updated_at = now_ms();
    db::put_record(app.store(), &record)?;

    Ok(SavedAddress {
        address: row_of(app, settings, &entries, &scope, &address)?,
        created,
        warnings,
    })
}

/// What to hold back.
#[derive(Clone, Debug, Default)]
pub struct Reservation {
    pub prefix_id: String,
    /// The first address; the first free one when it is left out.
    pub ip: Option<String>,
    /// How many, side by side.
    pub count: usize,
    pub hostname: String,
    pub description: String,
}

/// What a reservation wrote. `address` is the first one, which is the only one
/// unless several were asked for.
#[derive(Debug, serde::Serialize)]
pub struct Reserved {
    pub address: Address,
    pub addresses: Vec<Address>,
    pub created: bool,
    pub warnings: Vec<String>,
}

/// Hold addresses back: one, or several side by side. An address that is
/// already in use is a conflict naming who has it — the reservation is refused
/// rather than written over what the network says. Of several, either all are
/// held back or none is: half a block of addresses is no use to anybody.
pub fn reserve(app: &App, settings: &Settings, wish: &Reservation) -> AppResult<Reserved> {
    let entries = prefixes::load(app)?;
    let entry = prefixes::find(&entries, &wish.prefix_id)?;
    let count = wish.count;
    if count == 0 {
        return Err(
            AppError::invalid("no address was asked for: say how many, 1 or more")
                .with_details(json!({"field": "count"})),
        );
    }
    if count > MAX_NEXT {
        return Err(AppError::invalid(format!(
            "{count} addresses are more than can be held back at once ({MAX_NEXT})"
        ))
        .with_details(json!({"field": "count"})));
    }
    let addresses: Vec<Addr> = match wish.ip.as_deref().filter(|ip| !ip.trim().is_empty()) {
        Some(ip) => {
            let first = net::addr(ip)?;
            let last = first.value.checked_add(count as u128 - 1);
            let fits = entry.net.contains_addr(&first)
                && last.is_some_and(|last| {
                    count == 1 || (first.value.max(last) <= entry.net.host_range().1)
                });
            if !fits {
                return Err(AppError::invalid(if count == 1 {
                    format!("{} is not inside {}", first.text, entry.net.cidr())
                } else {
                    format!(
                        "{count} addresses from {} on do not fit in {}",
                        first.text,
                        entry.net.cidr()
                    )
                })
                .with_details(json!({"field": "ip"})));
            }
            (0..count as u128)
                .map(|at| Addr::new(first.family, first.value + at))
                .collect()
        }
        None => {
            let next = next_free(
                app,
                settings,
                &entries,
                entry,
                Wanted {
                    count,
                    skip_first: 0,
                    together: true,
                },
            )?;
            if next.addresses.is_empty() {
                return Err(AppError::conflict(match &next.widest {
                    Some(gap) if count > 1 => format!(
                        "{} has no {count} free addresses side by side: the widest gap has {}, from {} to {}",
                        entry.net.cidr(),
                        gap.count,
                        gap.start,
                        gap.end
                    ),
                    _ if next.skipped.dhcp_range > 0 => format!(
                        "{} has no address left outside of what is handed out by DHCP ({}). Make that range smaller where it is configured, or name an address yourself",
                        entry.net.cidr(),
                        next.handed_out
                            .iter()
                            .map(|run| format!("{} to {}", run.start, run.end))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    _ => format!(
                        "{} has no address left that is neither documented nor seen nor taken",
                        entry.net.cidr()
                    ),
                })
                .with_details(json!({"field": "count", "widest": next.widest})));
            }
            next.addresses
                .iter()
                .map(|ip| net::addr(ip))
                .collect::<AppResult<_>>()?
        }
    };
    for address in &addresses {
        refuse_when_spoken_for(app, settings, &entries, entry, address)?;
    }

    let mut warnings = Vec::new();
    for address in &addresses {
        if !entry.net.is_usable_host(address.value) {
            warnings.push(format!(
                "{} is the network, broadcast or anycast address of {}",
                address.text,
                entry.net.cidr()
            ));
        }
    }
    let servers = Servers::load(app.store(), &entry.scope, Some(&entry.net))?;
    // A server that gives the address to somebody else tomorrow has to be told
    // to leave it out; the record alone stops nobody.
    let mut giving: Vec<(String, Vec<&str>)> = Vec::new();
    for address in &addresses {
        for server in servers.of(address) {
            let called = server.called();
            match giving.iter_mut().find(|(known, _)| *known == called) {
                Some((_, list)) => list.push(&address.text),
                None => giving.push((called, vec![&address.text])),
            }
        }
    }
    for (called, list) in &giving {
        let (first, last) = (list[0], list[list.len() - 1]);
        let which = if first == last {
            first.to_string()
        } else {
            format!("{first} to {last}")
        };
        warnings.push(format!(
            "{called} hands out {which} as well, to whoever asks: leave it out there"
        ));
    }
    if giving.is_empty()
        && let Some(dhcp) = &entry.prefix.dhcp
        && addresses
            .iter()
            .any(|address| dhcp::is_handed_out(Some(entry), &Servers::default(), address))
    {
        warnings.push(format!(
            "a DHCP server may give out what is between {} and {}: leave it out there as well",
            dhcp.start, dhcp.end
        ));
    }
    let mut serving: Vec<String> = Vec::new();
    for served in servers.unknown() {
        let block = net::net(&served.cidr)?.net;
        if addresses.iter().any(|address| block.contains_addr(address))
            && !serving.contains(&served.device)
        {
            serving.push(served.device);
        }
    }
    if !serving.is_empty() {
        warnings.push(format!(
            "{} hands out addresses in this network, and nobody knows which: look there whether one of these is leased",
            serving.join(" and ")
        ));
    }
    let now = now_ms();
    let hostname = wish.hostname.trim();
    let records: Vec<AddressRecord> = addresses
        .iter()
        .enumerate()
        .map(|(at, address)| AddressRecord {
            ip: address.text.clone(),
            scope: entry.scope.clone(),
            prefix_id: Some(entry.prefix.id.clone()),
            status: Status::Reserved,
            // Ten rows with one name are ten rows nobody can tell apart.
            hostname: if count > 1 && !hostname.is_empty() {
                format!("{hostname}-{}", at + 1)
            } else {
                hostname.to_string()
            },
            description: wish.description.clone(),
            created_at: now,
            updated_at: now,
            ..AddressRecord::default()
        })
        .collect();
    // One transaction: all or none.
    db::put_records(app.store(), &records)?;
    let keys: Vec<(String, String)> = records
        .iter()
        .map(|record| (record.scope.clone(), record.ip.clone()))
        .collect();
    let rows = rows_of(app, settings, &entries, &keys)?;
    let address = rows
        .first()
        .cloned()
        .ok_or_else(|| AppError::internal("a reservation wrote nothing"))?;
    Ok(Reserved {
        address,
        addresses: rows,
        created: true,
        warnings,
    })
}

/// An address somebody or something already speaks for is not held back: the
/// refusal says who.
fn refuse_when_spoken_for(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    entry: &Entry,
    address: &Addr,
) -> AppResult<()> {
    let store = app.store();
    // A record of any kind means somebody has already spoken for the
    // address; changing what it says is `ipam.address.save`, not a second
    // reservation quietly winning.
    if let Some(existing) = db::record(store, &entry.scope, &address.text)? {
        let whose = match (&existing.hostname, &existing.device_id) {
            (hostname, _) if !hostname.is_empty() => format!(" as `{hostname}`"),
            (_, Some(id)) => match inventory::get(app, id) {
                Ok(device) => format!(" as an address of {}", device.name),
                Err(_) => " as an address of a device that is no longer in the inventory".into(),
            },
            _ => String::new(),
        };
        return Err(AppError::conflict(format!(
            "{} is already recorded{whose}{}",
            address.text,
            match existing.status {
                Status::Reserved => " (reserved)",
                Status::Dhcp => " (in the DHCP range)",
                _ => "",
            }
        ))
        .with_details(json!({"kind": "duplicate_ip", "ip": address.text, "field": "ip"})));
    }
    let observations = db::observations_of_ip(store, &entry.scope, &address.text)?;
    let floor = prefixes::arp_floor(settings, clock::ageing(app)?);
    if let Some(holder) = observations
        .iter()
        .find(|observation| !is_too_old(observation, floor) && !observation.is_silent())
    {
        // No timestamp in the sentence: `involved` below carries every
        // sighting with its own `collected_at`, so a caller can say when in
        // whatever form it says every other time.
        return Err(AppError::conflict(format!(
            "{} is in use: {}",
            address.text,
            match holder.kind {
                ObservationKind::Interface =>
                    format!("{} has it on {}", holder.device, holder.interface),
                ObservationKind::Arp => format!(
                    "{} answers for it in the ARP table of {}",
                    holder.mac.as_deref().unwrap_or("somebody"),
                    holder.place()
                ),
            }
        ))
        .with_details(json!({
            "kind": "duplicate_ip",
            "ip": address.text,
            "field": "ip",
            "involved": observations,
        })));
    }
    let around = entries
        .iter()
        .filter(|other| other.scope == entry.scope && other.net.contains_addr(address));
    let taken = Claims::on(store, &entry.scope, address)?
        .planned(around)
        .of(address);
    if let Some(why) = taken.first() {
        return Err(AppError::conflict(format!(
            "{} is taken although nothing answers on it: it is {}. To write down what it is for, edit the address instead",
            address.text, why.says
        ))
        .with_details(json!({
            "kind": "taken",
            "ip": address.text,
            "field": "ip",
            "taken": taken,
        })));
    }
    Ok(())
}

/// Delete the *record*. The sightings stay: the network does not stop saying
/// what it says because a plan was corrected.
#[derive(Debug, serde::Serialize)]
pub struct DeletedAddress {
    pub deleted: bool,
    pub ip: String,
    /// Sightings left behind, which is why the address may still be listed.
    pub observations_left: usize,
}

pub fn delete(app: &App, scope: &str, ip: &str) -> AppResult<DeletedAddress> {
    let address = net::addr(ip)?;
    let deleted = db::delete_record(app.store(), scope, &address.text)?;
    let left = db::observations_of_ip(app.store(), scope, &address.text)?.len();
    Ok(DeletedAddress {
        deleted,
        ip: address.text,
        observations_left: left,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observation(ip: &str, kind: ObservationKind, device: &str, interface: &str) -> Observation {
        Observation {
            ip: ip.to_string(),
            kind,
            device_id: format!("id-{device}"),
            device: device.to_string(),
            interface: interface.to_string(),
            prefix_len: (kind == ObservationKind::Interface).then_some(24),
            cidr: (kind == ObservationKind::Interface).then(|| format!("{ip}/24")),
            mac: None,
            vendor: None,
            scope: String::new(),
            first_seen: 1_000,
            last_seen: 2_000,
            answered_at: None,
            fixed: false,
            left_over: false,
            admin_up: None,
            oper_up: None,
            collected_at: 2_000,
            collector: "cli".into(),
            current: true,
        }
    }

    /// The row of an address nothing special is known about.
    fn composed(
        address: &Addr,
        record: Option<&AddressRecord>,
        observations: &[Observation],
    ) -> Address {
        compose(address, "", record, observations, None, Besides::default())
    }

    #[test]
    fn an_address_nobody_has_seen_or_written_down_is_free_not_available() {
        let address = net::addr("10.1.10.50").unwrap();
        let row = composed(&address, None, &[]);
        assert_eq!(row.status, Status::Free);
        assert!(!row.documented && !row.observed);
        assert_eq!((row.first_seen, row.last_seen), (None, None));
        assert!(row.observations.is_empty(), "there is no evidence to show");
    }

    #[test]
    fn a_record_and_a_sighting_stay_distinguishable_in_one_row() {
        let address = net::addr("10.1.10.5").unwrap();
        let record = AddressRecord {
            ip: "10.1.10.5".into(),
            hostname: "printer-3".into(),
            status: Status::Active,
            updated_at: 500,
            ..AddressRecord::default()
        };
        let seen = observation("10.1.10.5", ObservationKind::Arp, "SW1", "Vlan10");

        let documented_only = composed(&address, Some(&record), &[]);
        assert!(documented_only.documented && !documented_only.observed);
        assert_eq!(documented_only.source, AddressSource::Manual);
        assert_eq!(
            documented_only.last_seen, None,
            "nothing has answered on it"
        );
        assert_eq!(documented_only.documented_at, Some(500));

        let observed_only = composed(&address, None, std::slice::from_ref(&seen));
        assert!(!observed_only.documented && observed_only.observed);
        assert_eq!(observed_only.source, AddressSource::Arp);
        assert_eq!(observed_only.last_seen, Some(2_000));
        assert_eq!(observed_only.hostname, None, "nobody named it");

        let both = composed(&address, Some(&record), &[seen]);
        assert!(both.documented && both.observed);
        assert_eq!(
            both.source,
            AddressSource::Manual,
            "the record is the identity"
        );
        assert_eq!(both.hostname.as_deref(), Some("printer-3"));
        assert_eq!(both.observations.len(), 1, "the evidence is still there");
    }

    #[test]
    fn a_record_that_contradicts_the_network_is_reported_not_overwritten() {
        let address = net::addr("10.1.10.1").unwrap();
        let record = AddressRecord {
            ip: "10.1.10.1".into(),
            device_id: Some("id-SW1".into()),
            interface: Some("Vlan10".into()),
            mac: Some("aa:bb:cc:dd:ee:ff".into()),
            ..AddressRecord::default()
        };
        let mut seen = observation("10.1.10.1", ObservationKind::Interface, "SW2", "Vlan10");
        seen.mac = Some("00:11:22:33:44:55".into());
        let row = composed(&address, Some(&record), &[seen]);
        assert_eq!(
            row.device_id.as_deref(),
            Some("id-SW1"),
            "the record still says SW1"
        );
        let fields: Vec<&str> = row
            .disagreements
            .iter()
            .map(|disagreement| disagreement.field.as_str())
            .collect();
        assert_eq!(fields, ["device", "mac"]);
        assert_eq!(row.disagreements[0].observed, "id-SW2");

        // The same device on another interface is an interface disagreement.
        let moved = observation("10.1.10.1", ObservationKind::Interface, "SW1", "Vlan20");
        let row = composed(&address, Some(&record), &[moved]);
        assert_eq!(row.disagreements.len(), 1);
        assert_eq!(row.disagreements[0].field, "interface");

        // A MAC in another notation is the same MAC.
        let mut same = observation("10.1.10.1", ObservationKind::Interface, "SW1", "Vlan10");
        same.mac = Some("AABB.CCDD.EEFF".into());
        assert!(
            composed(&address, Some(&record), &[same])
                .disagreements
                .is_empty()
        );
    }

    #[test]
    fn the_interface_sighting_outranks_the_arp_one() {
        let address = net::addr("10.1.10.1").unwrap();
        let arp = observation("10.1.10.1", ObservationKind::Arp, "SW2", "Vlan10");
        let configured = observation("10.1.10.1", ObservationKind::Interface, "SW1", "Vlan10");
        let row = composed(&address, None, &[arp, configured]);
        assert_eq!(row.source, AddressSource::Interface);
        assert_eq!(
            row.device_id.as_deref(),
            Some("id-SW1"),
            "the device that has the address configured, not the one that saw it"
        );
        assert_eq!(row.observations.len(), 2, "both sightings are kept");
    }

    #[test]
    fn the_two_times_are_those_of_the_holder_that_is_shown() {
        let address = net::addr("10.1.10.7").unwrap();
        let seen = |mac: &str, first_seen: i64, last_seen: i64, current: bool| Observation {
            mac: Some(mac.into()),
            first_seen,
            last_seen,
            current,
            ..observation("10.1.10.7", ObservationKind::Arp, "DS1", "Vlan10")
        };
        // The laptop had it since March; the reader has had it since today.
        let laptop = seen("00:11:22:33:44:55", 100, 5_000, false);
        let reader = seen("00:aa:bb:cc:dd:ee", 6_000, 9_000, true);
        let row = composed(&address, None, &[laptop, reader]);
        assert_eq!(row.mac.as_deref(), Some("00:aa:bb:cc:dd:ee"));
        assert_eq!((row.first_seen, row.last_seen), (Some(6_000), Some(9_000)));
        assert_eq!(
            row.observations.len(),
            2,
            "the former one is still evidence"
        );
    }

    #[test]
    fn an_address_that_only_a_shut_interface_has_is_taken_and_not_in_use() {
        let address = net::addr("10.1.10.12").unwrap();
        let shut = Observation {
            admin_up: Some(false),
            ..observation("10.1.10.12", ObservationKind::Interface, "SW1", "Vlan99")
        };
        assert_eq!(
            composed(&address, None, std::slice::from_ref(&shut)).status,
            Status::Taken
        );
        // Somebody else answers for it meanwhile: they are the one it shows.
        let host = Observation {
            mac: Some("00:11:22:33:44:55".into()),
            ..observation("10.1.10.12", ObservationKind::Arp, "DS1", "Vlan10")
        };
        let row = composed(&address, None, &[shut, host]);
        assert_eq!(row.status, Status::Active);
        assert_eq!(row.source, AddressSource::Arp);
        // A record is a person's word, whatever the interface says.
        let record = AddressRecord {
            ip: address.text.clone(),
            status: Status::Reserved,
            ..AddressRecord::default()
        };
        assert_eq!(
            composed(&address, Some(&record), &[]).status,
            Status::Reserved
        );
    }
}
