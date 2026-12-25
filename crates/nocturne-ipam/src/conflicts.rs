//! Things that cannot all be true: one address on two devices, prefixes that
//! overlap, an address outside the prefix it claims, a gateway nobody is
//! configured with.
//!
//! Every conflict carries what it was decided from, and none of them is ever
//! resolved by this crate. Choosing which side is right is a change to a
//! device or to a record, and both of those are somebody's decision.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::store::Store;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppResult};

use crate::holders::{self, DAY_MS, MINUTE_MS, Owner, REMEMBERED_MS, Span, Stay};
use crate::model::{
    AddressRecord, Conflict, ConflictKind, Holder, Involved, Observation, ObservationKind, Settings,
};
use crate::net::{self, Addr};
use crate::prefixes::{self, Entry};
use crate::{db, identity, taken};

/// The redundancy protocol a well-known virtual MAC belongs to, if any.
///
/// A virtual address is shared on purpose: two routers answering for it is
/// the feature working, not a duplicate.
pub fn virtual_protocol(mac: &str) -> Option<&'static str> {
    let bare = db::bare_mac(mac).to_ascii_lowercase();
    if bare.len() != 12 {
        return None;
    }
    // Ranges from the protocol specifications: the last byte (or nibbles) is
    // the group number.
    if bare.starts_with("00000c07ac") {
        return Some("HSRP");
    }
    if bare.starts_with("00000c9ff") {
        return Some("HSRPv2");
    }
    if bare.starts_with("000573a00") {
        return Some("HSRPv2 (IPv6)");
    }
    if bare.starts_with("00005e0001") {
        return Some("VRRP");
    }
    if bare.starts_with("00005e0002") {
        return Some("VRRPv3 (IPv6)");
    }
    if bare.starts_with("0007b400") {
        return Some("GLBP");
    }
    None
}

/// How many unfiled records one report names. A plan where thousands of
/// addresses sit in no prefix has one problem, not thousands of them.
const MAX_UNFILED: usize = 500;

/// Without an age an entry says that its host was there within this time:
/// what the platforms that print none keep an entry for (twenty minutes on two
/// of them, less on the others), with a margin.
const CACHED_MS: i64 = 30 * MINUTE_MS;

/// Readings rarer than the window cannot show what happens within it. There,
/// an address that goes back and forth **twice** within a day says the same.
const RARE_MS: i64 = DAY_MS;

// ---------------------------------------------------------- one address, two

/// What tells that an address has two holders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// Two devices have it configured.
    Configured,
    /// Two answer for it at the same time, in the tables of two routers or in
    /// one while a device has it configured.
    Answered,
    /// It goes from one to the other and back.
    ChangedHands,
}

/// One address, more than one holder.
#[derive(Clone, Debug, PartialEq)]
pub struct Dispute {
    pub scope: String,
    pub address: Addr,
    pub why: Why,
    /// The best evidence for each holder, the one that is there now first.
    pub sides: Vec<Side>,
    /// How often it changed hands within the last day, in the table that
    /// showed it, and when it last did.
    pub changes: u32,
    pub last_change_at: Option<i64>,
}

/// One holder and where it was seen.
#[derive(Clone, Debug, PartialEq)]
pub struct Side {
    pub stay: Stay,
    /// The address as configured, for a device that has it configured.
    pub cidr: Option<String>,
}

impl Side {
    fn of(sighting: &Observation, address: &Addr) -> Side {
        Side {
            stay: Stay {
                scope: sighting.scope.clone(),
                kind: Some(sighting.kind),
                device_id: sighting.device_id.clone(),
                device: sighting.device.clone(),
                interface: sighting.interface.clone(),
                address: address.clone(),
                mac: holders::bare(sighting.mac.as_deref()),
                first_seen: sighting.first_seen,
                last_seen: sighting.last_seen,
                until: None,
                open: sighting.current,
            },
            cidr: sighting.cidr.clone(),
        }
    }
}

/// Everything known about one address when it is judged.
#[derive(Debug)]
pub struct Case<'a> {
    pub address: &'a Addr,
    /// The current sightings: configured addresses and ARP entries.
    pub sightings: &'a [Observation],
    /// Who had it within the last day.
    pub stays: &'a [Stay],
    /// A stored configuration shares the address between routers.
    pub shared: bool,
    /// The managed device behind each MAC that is one.
    pub owners: &'a BTreeMap<String, Owner>,
}

/// Who a MAC stands for: several MACs may be one device, or one group.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Who {
    /// The routers that share the address on purpose.
    Group,
    Device(String),
    Mac(String),
}

/// Decide whether one address has two holders.
///
/// Pure, and the only place it is decided: the list of conflicts, the cells
/// of a block, a row of a search and the alert all ask here, because three
/// copies of a rule are three rules.
///
/// A single hand-over is never one. A lease that moves from a laptop to a
/// tablet leaves the laptop's MAC in the other router's table for hours, and
/// an alarm about that teaches people to ignore alarms.
pub fn judge(settings: &Settings, case: &Case<'_>) -> Option<Dispute> {
    let arp_floor = |sighting: &&Observation| sighting.kind == ObservationKind::Arp;
    let is_virtual = |mac: &str| settings.recognise_virtual_macs && virtual_protocol(mac).is_some();
    let configured: Vec<&Observation> = case
        .sightings
        .iter()
        .filter(|sighting| {
            // An interface that is shut down has the address in its
            // configuration and nowhere else.
            sighting.kind == ObservationKind::Interface && sighting.admin_up != Some(false)
        })
        .collect();
    let shared = settings.recognise_virtual_macs
        && (case.shared
            || case
                .sightings
                .iter()
                .filter(arp_floor)
                .any(|sighting| is_virtual(&holders::bare(sighting.mac.as_deref())))
            || is_anycast(&configured));

    let who = |kind: ObservationKind, device_id: &str, mac: &str| -> Option<Who> {
        if kind == ObservationKind::Interface {
            return Some(if shared {
                Who::Group
            } else {
                Who::Device(device_id.to_string())
            });
        }
        if is_virtual(mac) {
            return Some(Who::Group);
        }
        match case.owners.get(mac) {
            Some(_) if shared => Some(Who::Group),
            // A router that answers for hosts behind it (proxy ARP) is not a
            // second host. A device with a single address of its own cannot be
            // doing that: it has moved here, and its own table is not read yet.
            Some(owner) if !owner.has_address && owner.addresses > 1 => None,
            Some(owner) => Some(Who::Device(owner.device_id.clone())),
            None if mac.is_empty() => None,
            None => Some(Who::Mac(mac.to_string())),
        }
    };

    if let Some(sides) = two_configured(settings, case, &configured, shared) {
        return Some(dispute(case, Why::Configured, sides, 0, None));
    }

    // -------------------------------------------------- back and forth
    let mut tables: BTreeMap<(&str, &str), Vec<(&Stay, Who)>> = BTreeMap::new();
    for stay in case.stays {
        if stay.kind == Some(ObservationKind::Arp)
            && let Some(who) = who(ObservationKind::Arp, &stay.device_id, &stay.mac)
        {
            tables
                .entry((&stay.device_id, &stay.interface))
                .or_default()
                .push((stay, who));
        }
    }
    let window = i64::from(settings.mac_change_window_minutes) * MINUTE_MS;
    for table in tables.values_mut() {
        table.sort_by_key(|(stay, _)| (stay.first_seen, stay.last_seen));
        let Some((one, other, last_change_at)) = back_and_forth(table, window) else {
            continue;
        };
        let latest = |who: &Who| {
            table
                .iter()
                .filter(|(_, of)| of == who)
                .max_by_key(|(stay, _)| (stay.open, stay.last_seen))
                .map(|(stay, _)| Side {
                    stay: (*stay).clone(),
                    cidr: None,
                })
        };
        let changes = table.windows(2).filter(|pair| pair[0].1 != pair[1].1);
        return Some(dispute(
            case,
            Why::ChangedHands,
            [latest(&one), latest(&other)].into_iter().flatten().collect(),
            u32::try_from(changes.count()).unwrap_or(u32::MAX),
            Some(last_change_at),
        ));
    }

    // ------------------------------------------- two who answer at one time
    let claims: Vec<(&Observation, Who)> = case
        .sightings
        .iter()
        .filter(|sighting| match sighting.kind {
            // A link that is down answers nobody, and without its MAC nobody
            // can say that somebody else's is not its own.
            ObservationKind::Interface => {
                sighting.admin_up != Some(false)
                    && sighting.oper_up != Some(false)
                    && sighting.mac.is_some()
            }
            // An entry that does not age was not put there by an answer.
            ObservationKind::Arp => sighting.current && !sighting.fixed,
        })
        .filter_map(|sighting| {
            who(
                sighting.kind,
                &sighting.device_id,
                &holders::bare(sighting.mac.as_deref()),
            )
            .map(|who| (sighting, who))
        })
        .collect();
    for (at, (one, who_one)) in claims.iter().enumerate() {
        for (other, who_other) in &claims[at + 1..] {
            if who_one != who_other
                && !(one.kind == ObservationKind::Interface
                    && other.kind == ObservationKind::Interface)
                && heard_since(one) > other.first_seen
                && heard_since(other) > one.first_seen
            {
                return Some(dispute(
                    case,
                    Why::Answered,
                    vec![Side::of(one, case.address), Side::of(other, case.address)],
                    0,
                    None,
                ));
            }
        }
    }
    None
}

fn dispute(
    case: &Case<'_>,
    why: Why,
    mut sides: Vec<Side>,
    changes: u32,
    last_change_at: Option<i64>,
) -> Dispute {
    sides.sort_by_key(|side| std::cmp::Reverse((side.stay.open, side.stay.last_seen)));
    Dispute {
        scope: sides
            .first()
            .map(|side| side.stay.scope.clone())
            .unwrap_or_default(),
        address: case.address.clone(),
        why,
        sides,
        changes,
        last_change_at,
    }
}

/// The moment since which the holder is known to have been heard from: the
/// earliest its last answer can have been.
///
/// Two holders are both there when each was heard from after the other had
/// first appeared. When that is not certain, one may have handed over to the
/// other, and one hand-over explains everything.
fn heard_since(sighting: &Observation) -> i64 {
    match (sighting.kind, sighting.answered_at) {
        (ObservationKind::Interface, _) => sighting.last_seen,
        // Ages are printed in whole minutes, rounded down.
        (ObservationKind::Arp, Some(at)) => at - MINUTE_MS,
        (ObservationKind::Arp, None) => sighting.last_seen - CACHED_MS,
    }
}

/// A host address on loopbacks: the same on every router that has it, by
/// design, and never spoken for in an ARP table.
fn is_anycast(configured: &[&Observation]) -> bool {
    !configured.is_empty()
        && configured.iter().all(|sighting| {
            let host = if sighting.ip.contains(':') { 128 } else { 32 };
            sighting.prefix_len == Some(host)
                && sighting.interface.to_ascii_lowercase().starts_with("lo")
        })
}

/// Two devices with one address in their configuration.
fn two_configured(
    settings: &Settings,
    case: &Case<'_>,
    configured: &[&Observation],
    shared: bool,
) -> Option<Vec<Side>> {
    if shared {
        return None;
    }
    let macs: BTreeSet<String> = configured
        .iter()
        .map(|sighting| holders::bare(sighting.mac.as_deref()))
        .collect();
    let devices_of = |sightings: &[&Observation]| -> usize {
        sightings
            .iter()
            .map(|sighting| sighting.device_id.as_str())
            .collect::<BTreeSet<_>>()
            .len()
    };
    if devices_of(configured) < 2 {
        return None;
    }
    if macs.len() == 1 && !macs.contains("") {
        // One address and one MAC on several devices: a gateway that is
        // everywhere, and nothing that could be told apart anyway.
        return None;
    }
    // A device that was read long before the other one had the address, and
    // whom no table has seen on it since, has given it up. Read within one
    // round the two contradict each other, whichever was read first.
    let window = i64::from(settings.mac_change_window_minutes) * MINUTE_MS;
    let standing: Vec<&Observation> = configured
        .iter()
        .copied()
        .filter(|one| {
            !configured.iter().any(|other| {
                other.device_id != one.device_id
                    && one.last_seen + window < other.first_seen
                    && only_one_answers(case.sightings, other, one)
            })
        })
        .collect();
    (devices_of(&standing) >= 2).then(|| {
        standing
            .iter()
            .map(|sighting| Side::of(sighting, case.address))
            .collect()
    })
}

/// Since `holder` got the address, has it answered, and `former` not?
fn only_one_answers(sightings: &[Observation], holder: &Observation, former: &Observation) -> bool {
    let (Some(has), Some(had)) = (&holder.mac, &former.mac) else {
        return false;
    };
    let heard = |mac: &str| {
        sightings.iter().any(|sighting| {
            sighting.kind == ObservationKind::Arp
                && sighting.current
                && sighting.last_seen >= holder.first_seen
                && holders::bare(sighting.mac.as_deref()) == holders::bare(Some(mac))
        })
    };
    heard(has) && !heard(had)
}

/// Find an address that went from one holder to another **and back** in one
/// table: `(the one that came back, the one in between, when it last did)`.
///
/// It is over when the table has shown the same holder for as long as the
/// change may take. That is measured against the table's newest reading and
/// not against the clock: when nobody reads any more, nothing has ended.
fn back_and_forth(table: &[(&Stay, Who)], window: i64) -> Option<(Who, Who, i64)> {
    let newest = table.iter().map(|(stay, _)| stay.last_seen).max()?;
    let mut found = None;
    for (at, (back, who)) in table.iter().enumerate() {
        // The last time it was there before.
        let Some(before) = table[..at].iter().rposition(|(_, of)| of == who) else {
            continue;
        };
        let Some((_, between)) = table[before + 1..at].iter().rev().find(|(_, of)| of != who)
        else {
            continue;
        };
        let away = back.first_seen - table[before].0.last_seen;
        if away <= window && newest - back.first_seen <= window {
            found = Some((who.clone(), between.clone(), back.first_seen));
            continue;
        }
        // The other one came back before that as well, each time in the very
        // next reading: twice is no accident, however rarely the table is read.
        let earlier = table[..before].iter().rposition(|(_, of)| of == between);
        if let Some(earlier) = earlier
            && back.first_seen - table[earlier].0.last_seen <= RARE_MS
            && table[earlier..=at]
                .windows(2)
                .all(|pair| pair[1].0.first_seen - pair[0].0.last_seen <= REMEMBERED_MS)
            && newest - back.first_seen <= REMEMBERED_MS.max(window)
        {
            found = Some((who.clone(), between.clone(), back.first_seen));
        }
    }
    found
}

/// The disputes of some addresses, by namespace and address.
#[derive(Clone, Debug, Default)]
pub struct Disputes(BTreeMap<(String, String), Dispute>);

impl Disputes {
    pub fn get(&self, scope: &str, ip: &str) -> Option<&Dispute> {
        self.0.get(&(scope.to_string(), ip.to_string()))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Dispute> {
        self.0.values()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Judge the addresses of a span, every one that more than one holder has
/// been seen on.
pub fn disputes(store: &Store, settings: &Settings, span: Span<'_>) -> AppResult<Disputes> {
    let mut found = Disputes::default();
    let Some(newest) = holders::newest_reading(store)? else {
        return Ok(found);
    };
    let since = newest - RARE_MS;
    let floor = prefixes::arp_floor(settings, now_ms());
    for (scope, address) in holders::shared_since(store, span, since)? {
        let mut sightings = db::observations_of_ip(store, &scope, &address.text)?;
        sightings.retain(|sighting| {
            sighting.kind == ObservationKind::Interface || sighting.last_seen >= floor
        });
        let stays = holders::stays_since(store, &scope, &address, since)?;
        let mut owners: BTreeMap<String, Owner> = BTreeMap::new();
        let macs: BTreeSet<String> = sightings
            .iter()
            .map(|sighting| holders::bare(sighting.mac.as_deref()))
            .chain(stays.iter().map(|stay| stay.mac.clone()))
            .collect();
        for mac in macs {
            if let Some(owner) = holders::owner_of(store, &scope, &mac, Some(&address))? {
                owners.insert(mac, owner);
            }
        }
        let case = Case {
            address: &address,
            sightings: &sightings,
            stays: &stays,
            shared: taken::is_shared(store, &scope, &address)?,
            owners: &owners,
        };
        if let Some(mut dispute) = judge(settings, &case) {
            dispute.scope = scope.clone();
            found.0.insert((scope, address.text.clone()), dispute);
        }
    }
    Ok(found)
}

/// The holders of a disputed address, named.
pub fn holders_of(store: &Store, dispute: &Dispute) -> AppResult<Vec<Holder>> {
    dispute
        .sides
        .iter()
        .map(|side| identity::holder(store, &side.stay))
        .collect()
}

fn sentence(settings: &Settings, dispute: &Dispute, holders: &[Holder]) -> String {
    let ip = &dispute.address.text;
    let place = |side: &Side| {
        if side.stay.interface.is_empty() {
            side.stay.device.clone()
        } else {
            format!("{} ({})", side.stay.device, side.stay.interface)
        }
    };
    match dispute.why {
        Why::Configured => {
            let devices: BTreeSet<&str> = dispute
                .sides
                .iter()
                .map(|side| side.stay.device_id.as_str())
                .collect();
            format!(
                "{ip} is configured on {} different devices: {}",
                devices.len(),
                dispute
                    .sides
                    .iter()
                    .map(place)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
        Why::Answered => {
            let parts: Vec<String> = dispute
                .sides
                .iter()
                .zip(holders)
                .map(|(side, holder)| match side.stay.kind {
                    Some(ObservationKind::Interface) => {
                        format!("it is configured on {}", place(side))
                    }
                    _ => format!(
                        "{} answers for it in the table of {}",
                        identity::label(holder),
                        place(side)
                    ),
                })
                .collect();
            format!("{ip} has two holders at once: {}", parts.join(", and "))
        }
        Why::ChangedHands => {
            let names: Vec<String> = holders.iter().map(identity::label).collect();
            let table = dispute.sides.first().map(place).unwrap_or_default();
            format!(
                "{ip} goes back and forth between {} in the table of {table}. It is over when \
                 the table has shown one of them for {} without a change",
                names.join(" and "),
                minutes(settings.mac_change_window_minutes)
            )
        }
    }
}

/// "an hour", "45 minutes".
fn minutes(count: u32) -> String {
    match count {
        60 => "an hour".to_string(),
        1 => "a minute".to_string(),
        count if count % 60 == 0 => format!("{} hours", count / 60),
        count => format!("{count} minutes"),
    }
}

/// The id of the conflict about who has an address, and the key its alert is
/// raised under. Anything else that hears of the same trouble (a router's own
/// log line about a duplicate address) raises under this key too, and one
/// trouble stays one alert. It is part of the contract: `docs/dev/features/
/// ipam.md`.
pub fn duplicate_key(scope: &str, ip: &str) -> String {
    if scope.is_empty() {
        format!("ipam:duplicate_ip:{ip}")
    } else {
        format!("ipam:duplicate_ip:{scope}:{ip}")
    }
}

fn conflict_of(
    store: &Store,
    settings: &Settings,
    entries: &[Entry],
    dispute: &Dispute,
) -> AppResult<Conflict> {
    let holders = holders_of(store, dispute)?;
    let detail = sentence(settings, dispute, &holders);
    let changed = dispute.why == Why::ChangedHands;
    Ok(Conflict {
        id: duplicate_key(&dispute.scope, &dispute.address.text),
        kind: ConflictKind::DuplicateIp,
        subject: dispute.address.text.clone(),
        detail,
        involved: dispute
            .sides
            .iter()
            .zip(holders)
            .map(|(side, holder)| Involved {
                kind: "observation".to_string(),
                device_id: Some(side.stay.device_id.clone()),
                device: Some(side.stay.device.clone()),
                interface: Some(side.stay.interface.clone()),
                ip: Some(side.stay.address.text.clone()),
                cidr: side.cidr.clone(),
                mac: holder.mac.clone(),
                collected_at: Some(side.stay.last_seen),
                holder: Some(holder),
                ..Involved::default()
            })
            .collect(),
        scope: dispute.scope.clone(),
        lab: None,
        prefix_id: prefixes::containing(entries, &dispute.scope, &dispute.address)
            .map(|entry| entry.prefix.id.clone()),
        changes: changed.then_some(dispute.changes),
        last_change_at: dispute.last_change_at,
        dismissed: None,
    })
}

// ------------------------------------------------------------- every conflict

/// Every conflict, plus a quick index so an address row can say it is in one.
#[derive(Debug, Default)]
pub struct Report {
    pub conflicts: Vec<Conflict>,
    pub disputes: Disputes,
    conflicting: BTreeSet<(String, String)>,
}

impl Report {
    pub fn has(&self, scope: &str, ip: &str) -> bool {
        self.conflicting
            .contains(&(scope.to_string(), ip.to_string()))
    }

    fn add_address(&mut self, scope: &str, ip: &str, conflict: Conflict) {
        self.conflicting.insert((scope.to_string(), ip.to_string()));
        self.conflicts.push(conflict);
    }
}

/// What the conflicts between records have in common.
fn between_records(id: String, kind: ConflictKind, scope: &str, subject: &str) -> Conflict {
    Conflict {
        id,
        kind,
        subject: subject.to_string(),
        detail: String::new(),
        involved: Vec::new(),
        scope: scope.to_string(),
        lab: None,
        prefix_id: None,
        changes: None,
        last_change_at: None,
        dismissed: None,
    }
}

/// Look for every kind of conflict across the whole estate.
pub fn detect(app: &App, settings: &Settings, entries: &[Entry]) -> AppResult<Report> {
    let store = app.store();
    let mut report = Report {
        disputes: disputes(store, settings, Span::Everywhere)?,
        ..Report::default()
    };

    // ------------------------------------------------ one address, two holders
    let found: Vec<Conflict> = report
        .disputes
        .iter()
        .map(|dispute| conflict_of(store, settings, entries, dispute))
        .collect::<AppResult<_>>()?;
    for conflict in found {
        let (scope, ip) = (conflict.scope.clone(), conflict.subject.clone());
        report.add_address(&scope, &ip, conflict);
    }

    // ------------------------------------------------------ overlapping blocks
    for (index, entry) in entries.iter().enumerate() {
        for other in entries.iter().skip(index + 1) {
            if other.scope != entry.scope || other.net.family != entry.net.family {
                continue;
            }
            if other.net.base > entry.net.last() {
                // Entries are in address order, so nothing further can overlap.
                break;
            }
            if entry.net.contains_net(&other.net) || other.net.contains_net(&entry.net) {
                continue;
            }
            if entry.net.overlaps(&other.net) {
                report.conflicts.push(Conflict {
                    prefix_id: Some(entry.prefix.id.clone()),
                    detail: format!(
                        "{} overlaps {} without either containing the other",
                        entry.prefix.cidr, other.prefix.cidr
                    ),
                    involved: vec![
                        Involved {
                            prefix_id: Some(entry.prefix.id.clone()),
                            cidr: Some(entry.prefix.cidr.clone()),
                            ..Involved::record()
                        },
                        Involved {
                            prefix_id: Some(other.prefix.id.clone()),
                            cidr: Some(other.prefix.cidr.clone()),
                            ..Involved::record()
                        },
                    ],
                    ..between_records(
                        format!("ipam:overlap:{}:{}", entry.prefix.id, other.prefix.id),
                        ConflictKind::Overlap,
                        &entry.scope,
                        &entry.prefix.cidr,
                    )
                });
            }
        }
    }

    // ------------------------------------- a record outside the prefix it claims
    for entry in entries {
        for record in db::records_outside(app.store(), &entry.prefix.id, &entry.net)? {
            let Ok(address) = net::addr(&record.ip) else {
                continue;
            };
            report.add_address(
                &record.scope,
                &record.ip,
                Conflict {
                    prefix_id: Some(entry.prefix.id.clone()),
                    detail: format!(
                        "{} is recorded in {} but is not inside it{}",
                        record.ip,
                        entry.prefix.cidr,
                        match prefixes::containing(entries, &record.scope, &address) {
                            Some(real) => format!(" (it is inside {})", real.prefix.cidr),
                            None => String::new(),
                        }
                    ),
                    involved: vec![Involved {
                        ip: Some(record.ip.clone()),
                        prefix_id: Some(entry.prefix.id.clone()),
                        cidr: Some(entry.prefix.cidr.clone()),
                        ..Involved::record()
                    }],
                    ..outside(&record)
                },
            );
        }
    }
    // A record that names no prefix, and that none contains.
    for record in db::unfiled_records(app.store(), MAX_UNFILED)? {
        let Ok(address) = net::addr(&record.ip) else {
            continue;
        };
        if prefixes::containing(entries, &record.scope, &address).is_some() {
            continue;
        }
        report.add_address(
            &record.scope,
            &record.ip,
            Conflict {
                detail: format!(
                    "{} is documented but no prefix on record contains it",
                    record.ip
                ),
                involved: vec![Involved {
                    ip: Some(record.ip.clone()),
                    ..Involved::record()
                }],
                ..outside(&record)
            },
        );
    }

    // -------------------------------------------------- the documented gateway
    for entry in entries {
        let Some(gateway) = &entry.prefix.gateway else {
            continue;
        };
        let Ok(documented) = net::addr(gateway) else {
            continue;
        };
        let inside = db::interfaces_in(app.store(), &entry.scope, &entry.net, 200)?;
        if inside.is_empty() {
            // Nothing is configured in this prefix, so there is nothing to
            // disagree with. Saying "mismatch" here would be inventing a fault.
            continue;
        }
        if inside
            .iter()
            .any(|observation| observation.ip == documented.text)
        {
            continue;
        }
        let configured: Vec<String> = inside
            .iter()
            .map(|observation| {
                format!(
                    "{} on {} ({})",
                    observation.ip, observation.device, observation.interface
                )
            })
            .collect();
        report.conflicts.push(Conflict {
            prefix_id: Some(entry.prefix.id.clone()),
            detail: format!(
                "{} says its gateway is {}, but nothing in it is configured with that address; what is configured: {}",
                entry.prefix.cidr,
                documented.text,
                configured.join(", ")
            ),
            involved: std::iter::once(Involved {
                prefix_id: Some(entry.prefix.id.clone()),
                cidr: Some(entry.prefix.cidr.clone()),
                ip: Some(documented.text.clone()),
                ..Involved::record()
            })
            .chain(inside.iter().map(Involved::observation))
            .collect(),
            ..between_records(
                format!("ipam:gateway:{}", entry.prefix.id),
                ConflictKind::GatewayMismatch,
                &entry.scope,
                &entry.prefix.cidr,
            )
        });
    }

    report.conflicts.sort_by(|a, b| {
        (format!("{:?}", a.kind), &a.subject).cmp(&(format!("{:?}", b.kind), &b.subject))
    });
    Ok(report)
}

fn outside(record: &AddressRecord) -> Conflict {
    between_records(
        format!("ipam:outside:{}:{}", record.scope, record.ip),
        ConflictKind::OutsideAnyPrefix,
        &record.scope,
        &record.ip,
    )
}

/// A record that claims a prefix it is not in, or that no prefix contains.
pub fn is_misfiled(entries: &[Entry], record: &AddressRecord) -> bool {
    let Ok(address) = net::addr(&record.ip) else {
        return false;
    };
    match &record.prefix_id {
        Some(id) => entries
            .iter()
            .find(|entry| &entry.prefix.id == id)
            .is_some_and(|entry| !entry.net.contains_addr(&address)),
        None => prefixes::containing(entries, &record.scope, &address).is_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_well_known_virtual_macs_are_recognised() {
        assert_eq!(virtual_protocol("0000.0c07.ac0a"), Some("HSRP"));
        assert_eq!(virtual_protocol("00:00:0c:9f:f0:01"), Some("HSRPv2"));
        assert_eq!(virtual_protocol("0005.73a0.0001"), Some("HSRPv2 (IPv6)"));
        assert_eq!(virtual_protocol("00-00-5E-00-01-2A"), Some("VRRP"));
        assert_eq!(virtual_protocol("0000.5e00.0201"), Some("VRRPv3 (IPv6)"));
        assert_eq!(virtual_protocol("0007.b400.0a01"), Some("GLBP"));
        // A real card is not a virtual address.
        assert_eq!(virtual_protocol("0000.0c12.3456"), None);
        assert_eq!(virtual_protocol("aa:bb:cc:dd:ee:ff"), None);
        assert_eq!(virtual_protocol("nonsense"), None);
    }
}
