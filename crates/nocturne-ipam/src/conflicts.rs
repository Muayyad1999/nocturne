//! Things that cannot all be true: one address on two devices, prefixes that
//! overlap, an address outside the prefix it claims, a gateway nobody is
//! configured with.
//!
//! Every conflict carries what it was decided from, and none of them is ever
//! resolved by this crate. Choosing which side is right is a change to a
//! device or to a record, and both of those are somebody's decision.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::store::Store;
use nocturne_app::{App, AppError, AppResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::holders::{self, DAY_MS, MINUTE_MS, Owner, REMEMBERED_MS, Span, Stay};
use crate::identity::{self, Nameplate};
use crate::labs::Labs;
use crate::model::{
    AddressRecord, Conflict, ConflictKind, Dismissed, Holder, Involved, Observation,
    ObservationKind, Settings,
};
use crate::net::{self, Addr};
use crate::prefixes::{self, Entry};
use crate::{clock, db, dhcp, taken};

/// The redundancy protocol a well-known virtual MAC belongs to, or
/// [`CLUSTER`], if any.
///
/// A virtual address is shared on purpose: two routers answering for it is
/// the feature working, not a duplicate.
pub fn virtual_protocol(mac: &str) -> Option<&'static str> {
    let bare = db::bare_mac(mac).to_ascii_lowercase();
    if bare.len() != 12 || !bare.is_ascii() {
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
    // The MAC of a group of machines on the address of one host. Load
    // balancers and firewalls in a cluster do that, so that each of them hears
    // everything that is sent to it.
    let first = u8::from_str_radix(&bare[..2], 16).ok()?;
    (first & 1 == 1 && bare != "ffffffffffff").then_some(CLUSTER)
}

/// What [`virtual_protocol`] says of a cluster, which has no protocol to name.
pub const CLUSTER: &str = "cluster";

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
    /// Where it goes back and forth: how it does.
    pub flapping: Option<Flapping>,
}

/// An address that goes from one holder to another and back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flapping {
    /// How often it changed hands within the last day, in the table that
    /// showed it, and when it last did.
    pub changes: u32,
    pub last_change_at: i64,
    /// How long that table has to show one holder before it is over.
    pub quiet_ms: i64,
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
                absent_at: None,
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
    /// The MACs that answer for a whole crowd of addresses at the moment.
    pub crowds: &'a BTreeSet<String>,
    /// Which entries of the inventory are one and the same device.
    pub same: &'a Same,
}

/// So many addresses in one table with one MAC are not one host's own: a
/// router or a firewall answers for the hosts behind it. A server with a
/// handful of addresses stays below it, and can have a conflict.
pub const A_CROWD: u32 = 16;

/// The entries of the inventory that are one device, by what it says of itself.
///
/// A switch that somebody entered a second time, under its other address or
/// its other name, has every one of its addresses twice. Calling that a clash
/// sends a person to renumber a switch that works. Calling two switches one
/// hides an outage, which is worse: [`Nameplate::is_same`] errs the other way.
#[derive(Clone, Debug, Default)]
pub struct Same(BTreeMap<String, String>);

impl Same {
    fn of(plates: &BTreeMap<String, Nameplate>) -> Same {
        let mut same: BTreeMap<String, String> = BTreeMap::new();
        let mut first: Vec<(&String, &Nameplate)> = Vec::new();
        for (device_id, plate) in plates {
            match first.iter().find(|(_, known)| known.is_same(plate)) {
                Some((stands_for, _)) => {
                    same.insert(device_id.clone(), (*stands_for).clone());
                }
                None => first.push((device_id, plate)),
            }
        }
        Same(same)
    }

    /// The entry that stands for all of them.
    pub fn one<'s>(&'s self, device_id: &'s str) -> &'s str {
        self.0.get(device_id).map_or(device_id, String::as_str)
    }
}

/// Which of these entries of the inventory are one device.
pub fn same_devices<'d>(
    app: &App,
    device_ids: impl IntoIterator<Item = &'d String>,
) -> AppResult<Same> {
    Ok(Same::of(
        &identity::Nameplates::new(app).of(device_ids.into_iter())?,
    ))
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
    let answered = |sighting: &&Observation| sighting.kind == ObservationKind::Arp;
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
                .filter(answered)
                .any(|sighting| is_virtual(&holders::bare(sighting.mac.as_deref())))
            || is_anycast(&configured));

    let who = |kind: ObservationKind, device_id: &str, mac: &str| -> Option<Who> {
        if kind == ObservationKind::Interface {
            return Some(if shared {
                Who::Group
            } else {
                Who::Device(case.same.one(device_id).to_string())
            });
        }
        if is_virtual(mac) {
            return Some(Who::Group);
        }
        // Nobody has to manage a router for it to answer for others.
        let of_many = case.crowds.contains(mac);
        match case.owners.get(mac) {
            Some(_) if shared => Some(Who::Group),
            Some(owner) if !owner.has_address && of_many => None,
            None if of_many => None,
            // A router that answers for hosts behind it (proxy ARP) is not a
            // second host. A device with a single address of its own cannot be
            // doing that: it has moved here, and its own table is not read yet.
            Some(owner) if !owner.has_address && owner.addresses > 1 => None,
            Some(owner) => Some(Who::Device(case.same.one(&owner.device_id).to_string())),
            None if mac.is_empty() => None,
            None => Some(Who::Mac(mac.to_string())),
        }
    };

    if let Some(sides) = two_configured(settings, case, &configured, shared) {
        return Some(dispute(case, Why::Configured, sides, None));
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
        let Some(back) = back_and_forth(table, window) else {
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
            [latest(&back.who), latest(&back.between)]
                .into_iter()
                .flatten()
                .collect(),
            Some(Flapping {
                changes: u32::try_from(changes.count()).unwrap_or(u32::MAX),
                last_change_at: back.at,
                quiet_ms: back.quiet_ms,
            }),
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
                    None,
                ));
            }
        }
    }
    None
}

fn dispute(case: &Case<'_>, why: Why, mut sides: Vec<Side>, flapping: Option<Flapping>) -> Dispute {
    sides.sort_by_key(|side| std::cmp::Reverse((side.stay.open, side.stay.last_seen)));
    Dispute {
        scope: sides
            .first()
            .map(|side| side.stay.scope.clone())
            .unwrap_or_default(),
        address: case.address.clone(),
        why,
        sides,
        flapping,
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
            .map(|sighting| case.same.one(&sighting.device_id))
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
                case.same.one(&other.device_id) != case.same.one(&one.device_id)
                    && one.last_seen + window < other.first_seen
                    && only_one_answers(case.sightings, other, one)
            })
        })
        .collect();
    (devices_of(&standing) >= 2).then(|| {
        // Of a device that was entered twice the entry read last speaks.
        let mut entry_of: BTreeMap<&str, &Observation> = BTreeMap::new();
        for sighting in &standing {
            let best = entry_of
                .entry(case.same.one(&sighting.device_id))
                .or_insert(sighting);
            if sighting.last_seen > best.last_seen {
                *best = sighting;
            }
        }
        standing
            .iter()
            .filter(|sighting| {
                entry_of
                    .get(case.same.one(&sighting.device_id))
                    .is_none_or(|best| best.device_id == sighting.device_id)
            })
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

/// A holder that came back, and what is known from it.
struct Back {
    who: Who,
    /// The one that had the address meanwhile.
    between: Who,
    /// When it last came back.
    at: i64,
    /// How long the table has to show one of them before it is over.
    quiet_ms: i64,
}

/// Find an address that went from one holder to another **and back** in one
/// table.
///
/// It is over when the table has shown the same holder for long enough. That
/// is measured against the table's newest reading and not against the clock:
/// when nobody reads any more, nothing has ended.
fn back_and_forth(table: &[(&Stay, Who)], window: i64) -> Option<Back> {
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
        let quiet_ms = if away <= window {
            window
        } else {
            // Read too rarely to show what happens within the window. When the
            // other one came back before that as well, each time in the very
            // next reading, it says the same: twice is no accident.
            let earlier = table[..before].iter().rposition(|(_, of)| of == between);
            let twice = earlier.is_some_and(|earlier| {
                back.first_seen - table[earlier].0.last_seen <= RARE_MS
                    && table[earlier..=at]
                        .windows(2)
                        .all(|pair| pair[1].0.first_seen - pair[0].0.last_seen <= REMEMBERED_MS)
            });
            if !twice {
                continue;
            }
            REMEMBERED_MS.max(window)
        };
        if newest - back.first_seen <= quiet_ms {
            found = Some(Back {
                who: who.clone(),
                between: between.clone(),
                at: back.first_seen,
                quiet_ms,
            });
        }
    }
    found
}

/// The disputes of some addresses, by namespace and address.
#[derive(Clone, Debug, Default)]
pub struct Disputes {
    of: BTreeMap<(String, String), Dispute>,
    /// What looked like one and is a device that was entered twice, by
    /// namespace and [`Nameplate::sign`].
    twice: BTreeMap<(String, String), Twice>,
}

/// One device with more than one entry in the inventory.
#[derive(Clone, Debug, Default)]
struct Twice {
    serial: String,
    /// An address each entry has, by the id of the entry.
    entries: BTreeMap<String, Observation>,
}

impl Disputes {
    pub fn get(&self, scope: &str, ip: &str) -> Option<&Dispute> {
        self.of.get(&(scope.to_string(), ip.to_string()))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Dispute> {
        self.of.values()
    }

    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// Note the entries of one device that have this address configured.
    fn note_twice(
        &mut self,
        scope: &str,
        sightings: &[Observation],
        plates: &BTreeMap<String, Nameplate>,
        same: &Same,
    ) {
        let mut of_one: BTreeMap<&str, BTreeMap<&String, &Observation>> = BTreeMap::new();
        for sighting in sightings {
            if sighting.kind == ObservationKind::Interface {
                of_one
                    .entry(same.one(&sighting.device_id))
                    .or_default()
                    .insert(&sighting.device_id, sighting);
            }
        }
        for (one, entries) in of_one {
            let Some(plate) = plates.get(one).filter(|_| entries.len() > 1) else {
                continue;
            };
            let twice = self
                .twice
                .entry((scope.to_string(), plate.sign()))
                .or_insert_with(|| Twice {
                    serial: plate.serial.clone(),
                    entries: BTreeMap::new(),
                });
            for (device_id, sighting) in entries {
                twice
                    .entries
                    .entry(device_id.clone())
                    .or_insert_with(|| sighting.clone());
            }
        }
    }
}

/// Judge the addresses of a span, every one that more than one holder has
/// been seen on.
pub fn disputes(app: &App, settings: &Settings, span: Span<'_>) -> AppResult<Disputes> {
    let store = app.store();
    let mut nameplates = identity::Nameplates::new(app);
    let mut found = Disputes::default();
    let Some(newest) = holders::newest_reading(store)? else {
        return Ok(found);
    };
    let since = newest - RARE_MS;
    let floor = prefixes::arp_floor(settings, clock::ageing(app)?);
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
        let mut crowds: BTreeSet<String> = BTreeSet::new();
        for mac in macs {
            if holders::answers_for(store, &scope, &mac, address.family)? >= A_CROWD {
                crowds.insert(mac.clone());
            }
            if let Some(owner) = holders::owner_of(store, &scope, &mac, Some(&address))? {
                owners.insert(mac, owner);
            }
        }
        let plates = nameplates.of(sightings
            .iter()
            .filter(|sighting| sighting.kind == ObservationKind::Interface)
            .map(|sighting| &sighting.device_id)
            .chain(owners.values().map(|owner| &owner.device_id)))?;
        let same = Same::of(&plates);
        found.note_twice(&scope, &sightings, &plates, &same);
        let case = Case {
            address: &address,
            sightings: &sightings,
            stays: &stays,
            shared: taken::is_shared(store, &scope, &address)?,
            owners: &owners,
            crowds: &crowds,
            same: &same,
        };
        if let Some(mut dispute) = judge(settings, &case) {
            dispute.scope = scope.clone();
            found.of.insert((scope, address.text.clone()), dispute);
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

fn sentence(dispute: &Dispute, holders: &[Holder]) -> String {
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
            let quiet_ms = dispute.flapping.map_or(0, |flapping| flapping.quiet_ms);
            format!(
                "{ip} goes back and forth between {} in the table of {table}; it is over when \
                 the table has shown one of them for {} without a change",
                names.join(" and "),
                minutes(quiet_ms / MINUTE_MS)
            )
        }
    }
}

/// "an hour", "45 minutes".
fn minutes(count: i64) -> String {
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
/// trouble stays one alert. That makes it part of the contract, and the
/// feature's specification names it.
pub fn duplicate_key(scope: &str, ip: &str) -> String {
    if scope.is_empty() {
        format!("ipam:duplicate_ip:{ip}")
    } else {
        format!("ipam:duplicate_ip:{scope}:{ip}")
    }
}

fn conflict_of(store: &Store, entries: &[Entry], dispute: &Dispute) -> AppResult<Conflict> {
    let holders = holders_of(store, dispute)?;
    let detail = sentence(dispute, &holders);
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
        changes: dispute.flapping.map(|flapping| flapping.changes),
        last_change_at: dispute.flapping.map(|flapping| flapping.last_change_at),
        dismissed: None,
    })
}

/// "AS1, AS2 and Block A".
pub fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [only] => (*only).to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What is said instead of a conflict where two entries are one device: that,
/// and which entries they are. One finding a device, however many of its
/// addresses they share.
fn entered_twice(entries: &[Entry], disputes: &Disputes) -> Vec<Conflict> {
    disputes
        .twice
        .iter()
        .map(|((scope, sign), twice)| {
            let mut sightings: Vec<&Observation> = twice.entries.values().collect();
            sightings.sort_by(|a, b| a.device.cmp(&b.device));
            let names: Vec<&str> = sightings
                .iter()
                .map(|sighting| sighting.device.as_str())
                .collect();
            let called = listed(&names);
            let first = sightings.first().and_then(|one| net::addr(&one.ip).ok());
            Conflict {
                prefix_id: first
                    .and_then(|address| prefixes::containing(entries, scope, &address))
                    .map(|entry| entry.prefix.id.clone()),
                detail: format!(
                    "{called} are one device: {} report the serial number {}. The addresses they \
                     share are no conflict; one of the entries is too many",
                    if names.len() == 2 { "both" } else { "all" },
                    twice.serial
                ),
                involved: sightings
                    .iter()
                    .map(|sighting| Involved::observation(sighting))
                    .collect(),
                ..plain(
                    format!("ipam:entered_twice:{scope}:{sign}"),
                    ConflictKind::EnteredTwice,
                    scope,
                    &called,
                )
            }
        })
        .collect()
}

// ------------------------------------------------------------- every conflict

/// Every conflict there is, those somebody has put aside among them.
#[derive(Debug, Default)]
pub struct Report {
    pub conflicts: Vec<Conflict>,
}

impl Report {
    /// Those that still want somebody's attention.
    pub fn open(&self) -> Vec<Conflict> {
        self.conflicts
            .iter()
            .filter(|conflict| conflict.dismissed.is_none())
            .cloned()
            .collect()
    }
}

/// What the conflicts between records and configurations have in common.
pub fn plain(id: String, kind: ConflictKind, scope: &str, subject: &str) -> Conflict {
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
    let disputes = disputes(app, settings, Span::Everywhere)?;
    let mut report = Report {
        conflicts: two_holders(store, entries, &disputes)?,
    };
    report.conflicts.extend(entered_twice(entries, &disputes));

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
                    ..plain(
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
        for record in db::records_outside(store, &entry.prefix.id, &entry.net)? {
            if let Some(conflict) = misfiled(entries, &record) {
                report.conflicts.push(conflict);
            }
        }
    }
    // A record that names no prefix, and that none contains.
    for record in db::unfiled_records(store, MAX_UNFILED)? {
        if let Some(conflict) = misfiled(entries, &record) {
            report.conflicts.push(conflict);
        }
    }

    // ---------------------------------------- what the configurations hand out
    report.conflicts.extend(dhcp::contradictions(app, entries)?);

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
            ..plain(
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
    finish(app, &mut report.conflicts)?;
    Ok(report)
}

fn two_holders(store: &Store, entries: &[Entry], disputes: &Disputes) -> AppResult<Vec<Conflict>> {
    disputes
        .iter()
        .map(|dispute| conflict_of(store, entries, dispute))
        .collect()
}

/// The addresses with two holders, those that were put aside among them.
pub fn duplicates(app: &App, settings: &Settings, entries: &[Entry]) -> AppResult<Vec<Conflict>> {
    let disputes = disputes(app, settings, Span::Everywhere)?;
    let mut found = two_holders(app.store(), entries, &disputes)?;
    finish(app, &mut found)?;
    Ok(found)
}

/// The conflicts one address is in, those that were put aside among them.
pub fn about(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    scope: &str,
    address: &Addr,
    record: Option<&AddressRecord>,
) -> AppResult<Vec<Conflict>> {
    let mut found = Vec::new();
    let disputes = disputes(app, settings, Span::One(scope, address))?;
    if let Some(dispute) = disputes.get(scope, &address.text) {
        found.push(conflict_of(app.store(), entries, dispute)?);
    }
    found.extend(entered_twice(entries, &disputes));
    found.extend(record.and_then(|record| misfiled(entries, record)));
    finish(app, &mut found)?;
    Ok(found)
}

/// What no conflict knows by itself: the name of its lab, and whether somebody
/// has put it aside.
fn finish(app: &App, conflicts: &mut [Conflict]) -> AppResult<()> {
    if conflicts.is_empty() {
        return Ok(());
    }
    let labs = Labs::load(app)?;
    let aside = put_aside(app.store(), clock::ageing(app)?)?;
    for conflict in conflicts {
        conflict.lab = labs.of(&conflict.scope);
        conflict.dismissed = aside
            .get(&conflict.id)
            .filter(|aside| parties(conflict).is_subset(&aside.parties))
            .map(|aside| aside.dismissed.clone());
    }
    Ok(())
}

/// A record that claims a prefix it is not in, or that no prefix contains.
fn misfiled(entries: &[Entry], record: &AddressRecord) -> Option<Conflict> {
    let address = net::addr(&record.ip).ok()?;
    let real = prefixes::containing(entries, &record.scope, &address);
    let claimed = match &record.prefix_id {
        Some(id) => {
            let entry = entries.iter().find(|entry| &entry.prefix.id == id)?;
            if entry.net.contains_addr(&address) {
                return None;
            }
            Some(entry)
        }
        None if real.is_some() => return None,
        None => None,
    };
    Some(Conflict {
        prefix_id: claimed.map(|entry| entry.prefix.id.clone()),
        detail: match claimed {
            Some(entry) => format!(
                "{} is recorded in {} but is not inside it{}",
                record.ip,
                entry.prefix.cidr,
                match real {
                    Some(real) => format!(" (it is inside {})", real.prefix.cidr),
                    None => String::new(),
                }
            ),
            None => format!(
                "{} is documented but no prefix on record contains it",
                record.ip
            ),
        },
        involved: vec![Involved {
            ip: Some(record.ip.clone()),
            prefix_id: claimed.map(|entry| entry.prefix.id.clone()),
            cidr: claimed.map(|entry| entry.prefix.cidr.clone()),
            ..Involved::record()
        }],
        ..plain(
            format!("ipam:outside:{}:{}", record.scope, record.ip),
            ConflictKind::OutsideAnyPrefix,
            &record.scope,
            &record.ip,
        )
    })
}

/// Whether [`misfiled`] would say something about this record.
pub fn is_misfiled(entries: &[Entry], record: &AddressRecord) -> bool {
    misfiled(entries, record).is_some()
}

// ---------------------------------------------------------------- put aside

/// What somebody has put aside, as a document a conflict.
const DISMISSED: &str = "ipam.dismissed";

/// The longest a conflict is put aside by days; for good is asked for by
/// leaving them out.
const MAX_DAYS: u32 = 3_650;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PutAside {
    id: String,
    scope: String,
    /// Whom it was about. The same address with somebody else in it is another
    /// conflict, and nobody has said a word about that one.
    parties: BTreeSet<String>,
    #[serde(flatten)]
    dismissed: Dismissed,
}

/// Who or what a conflict is between.
fn parties(conflict: &Conflict) -> BTreeSet<String> {
    conflict
        .involved
        .iter()
        .filter_map(|side| match (&side.holder, side.kind.as_str()) {
            (Some(holder), _) => holder.mac.clone().or_else(|| holder.device_id.clone()),
            (None, _) if conflict.kind == ConflictKind::EnteredTwice => side.device_id.clone(),
            // The records are what contradicts; the interfaces beside a wrong
            // gateway are only what was found instead, and one more of them is
            // no new conflict.
            (None, "record") => side.ip.clone().or_else(|| side.cidr.clone()),
            // Another router, another network or another address of it: that
            // is a new one. The same one read again an hour later is not.
            (None, "configuration") => Some(format!(
                "{} {}",
                side.device_id.as_deref().unwrap_or_default(),
                side.ip.as_ref().or(side.cidr.as_ref())?
            )),
            _ => None,
        })
        .collect()
}

/// What is put aside at this moment, by the id of its conflict.
fn put_aside(store: &Store, now: i64) -> AppResult<BTreeMap<String, PutAside>> {
    Ok(store
        .list::<PutAside>(DISMISSED)?
        .into_iter()
        .filter(|aside| aside.dismissed.until.is_none_or(|until| now < until))
        .map(|aside| (aside.id.clone(), aside))
        .collect())
}

/// Put a conflict aside: for some days, or for good. It is still there and
/// still in the answer that asks for everything; it no longer asks for
/// attention.
pub fn dismiss(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    id: &str,
    days: Option<u32>,
    note: &str,
    by: Option<&str>,
) -> AppResult<Conflict> {
    if let Some(days) = days
        && !(1..=MAX_DAYS).contains(&days)
    {
        return Err(AppError::invalid(format!(
            "a conflict is put aside for 1 to {MAX_DAYS} days, or for good when no days are given"
        ))
        .with_details(json!({"field": "days"})));
    }
    let mut conflict = detect(app, settings, entries)?
        .conflicts
        .into_iter()
        .find(|conflict| conflict.id == id)
        .ok_or_else(|| {
            AppError::new(
                "not_found",
                "this conflict is over: there is nothing left to put aside",
            )
        })?;
    let now = clock::look(app)?.present();
    let dismissed = Dismissed {
        at: now,
        until: days.map(|days| now + i64::from(days) * DAY_MS),
        by: by
            .map(str::trim)
            .filter(|by| !by.is_empty())
            .map(str::to_string),
        note: note.trim().to_string(),
    };
    app.store().put(
        DISMISSED,
        id,
        &PutAside {
            id: id.to_string(),
            scope: conflict.scope.clone(),
            parties: parties(&conflict),
            dismissed: dismissed.clone(),
        },
    )?;
    conflict.dismissed = Some(dismissed);
    Ok(conflict)
}

/// What was put aside on a day that is not here yet: what
/// [`settle_put_aside`] is about to change.
pub fn put_aside_after(store: &Store, now: i64) -> AppResult<Vec<Value>> {
    store
        .list::<PutAside>(DISMISSED)?
        .iter()
        .filter(|aside| aside.dismissed.at > now)
        .map(|aside| Ok(serde_json::to_value(aside)?))
        .collect()
}

/// What was put aside on a day that is not here yet is put aside today, for as
/// long as it was.
pub fn settle_put_aside(store: &Store, now: i64) -> AppResult<()> {
    for mut aside in store.list::<PutAside>(DISMISSED)? {
        if aside.dismissed.at > now {
            let days = aside
                .dismissed
                .until
                .map(|until| until - aside.dismissed.at);
            aside.dismissed.at = now;
            aside.dismissed.until = days.map(|days| now + days);
            store.put(DISMISSED, &aside.id, &aside)?;
        }
    }
    Ok(())
}

/// Undo [`settle_put_aside`], for what is still put aside.
pub fn unsettle_put_aside(store: &Store, before: &[Value]) -> AppResult<()> {
    for aside in before {
        let aside: PutAside = serde_json::from_value(aside.clone())?;
        if store.get::<PutAside>(DISMISSED, &aside.id)?.is_some() {
            store.put(DISMISSED, &aside.id, &aside)?;
        }
    }
    Ok(())
}

/// Take a conflict up again. `false` when it was not put aside.
pub fn reopen(app: &App, id: &str) -> AppResult<bool> {
    app.store().delete(DISMISSED, id)
}

/// What was put aside in a lab goes with it.
pub fn forget_scope(store: &Store, scope: &str) -> AppResult<()> {
    for aside in store.list::<PutAside>(DISMISSED)? {
        if aside.scope == scope {
            store.delete(DISMISSED, &aside.id)?;
        }
    }
    Ok(())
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
        assert_eq!(virtual_protocol("03bf.0a0a.0a05"), Some(CLUSTER));
        assert_eq!(virtual_protocol("0100.5e7f.0a05"), Some(CLUSTER));
        assert_eq!(virtual_protocol("ffff.ffff.ffff"), None);
        // A real card is not a virtual address.
        assert_eq!(virtual_protocol("0000.0c12.3456"), None);
        assert_eq!(virtual_protocol("aa:bb:cc:dd:ee:ff"), None);
        assert_eq!(virtual_protocol("nonsense"), None);
    }

    // ------------------------------------------------------------ the judge

    const A: &str = "001122334455";
    const B: &str = "00aabbccddee";
    const C: &str = "d4ca6d000001";
    /// Some day at noon; the rules know no clock, only differences.
    const NOON: i64 = 1_766_000_000_000;

    /// `minutes` after noon.
    fn after(minutes: i64) -> i64 {
        NOON + minutes * MINUTE_MS
    }

    fn address() -> Addr {
        net::addr("10.10.10.102").unwrap()
    }

    /// An entry in the ARP table of `router`, there from one reading to the
    /// other.
    fn entry(router: &str, mac: &str, from: i64, to: i64) -> Observation {
        Observation {
            ip: address().text,
            kind: ObservationKind::Arp,
            device_id: router.into(),
            device: router.into(),
            interface: "Vlan10".into(),
            prefix_len: None,
            cidr: None,
            mac: Some(identity::colon(mac)),
            vendor: None,
            scope: String::new(),
            first_seen: after(from),
            last_seen: after(to),
            answered_at: Some(after(to)),
            fixed: false,
            left_over: false,
            admin_up: None,
            oper_up: None,
            collected_at: after(to),
            collector: "cli".into(),
            current: true,
        }
    }

    fn configured(device: &str, mac: &str, from: i64, to: i64) -> Observation {
        Observation {
            kind: ObservationKind::Interface,
            prefix_len: Some(24),
            cidr: Some("10.10.10.102/24".into()),
            answered_at: None,
            admin_up: Some(true),
            oper_up: Some(true),
            ..entry(device, mac, from, to)
        }
    }

    /// A stay in the table of DS1, the only router.
    fn stay(mac: &str, from: i64, to: i64) -> Stay {
        Side::of(&entry("DS1", mac, from, to), &address()).stay
    }

    fn judged_with(
        sightings: &[Observation],
        stays: &[Stay],
        shared: bool,
        owners: &BTreeMap<String, Owner>,
    ) -> Option<Dispute> {
        judged_as(sightings, stays, shared, owners, &Same::default())
    }

    fn judged_as(
        sightings: &[Observation],
        stays: &[Stay],
        shared: bool,
        owners: &BTreeMap<String, Owner>,
        same: &Same,
    ) -> Option<Dispute> {
        judged_among(sightings, stays, shared, owners, same, &BTreeSet::new())
    }

    fn judged_among(
        sightings: &[Observation],
        stays: &[Stay],
        shared: bool,
        owners: &BTreeMap<String, Owner>,
        same: &Same,
        crowds: &BTreeSet<String>,
    ) -> Option<Dispute> {
        judge(
            &Settings::default(),
            &Case {
                address: &address(),
                sightings,
                stays,
                shared,
                owners,
                crowds,
                same,
            },
        )
    }

    /// The owners the interfaces themselves tell of, as the store does.
    fn owners(sightings: &[Observation]) -> BTreeMap<String, Owner> {
        sightings
            .iter()
            .filter(|sighting| sighting.kind == ObservationKind::Interface)
            .map(|sighting| {
                (
                    holders::bare(sighting.mac.as_deref()),
                    Owner {
                        device_id: sighting.device_id.clone(),
                        device: sighting.device.clone(),
                        interface: sighting.interface.clone(),
                        has_address: true,
                        addresses: 1,
                    },
                )
            })
            .collect()
    }

    fn judged(sightings: &[Observation], stays: &[Stay]) -> Option<Dispute> {
        judged_with(sightings, stays, false, &owners(sightings))
    }

    fn macs(dispute: &Dispute) -> Vec<&str> {
        dispute
            .sides
            .iter()
            .map(|side| side.stay.mac.as_str())
            .collect()
    }

    #[test]
    fn an_address_that_is_handed_over_once_is_no_conflict() {
        // A laptop's lease until 04:32, a card reader's from 04:40.
        assert_eq!(judged(&[], &[stay(A, -600, -8), stay(B, 0, 60)]), None);
        // The former holder is still in the other router's table, where it
        // answered for the last time long before.
        let remembered = Observation {
            answered_at: Some(after(-8)),
            ..entry("DS2", A, -600, 60)
        };
        assert_eq!(
            judged(
                &[entry("DS1", B, 0, 60), remembered],
                &[stay(A, -600, -8), stay(B, 0, 60)]
            ),
            None
        );
    }

    #[test]
    fn an_address_that_goes_back_and_forth_behind_one_router_has_two_holders() {
        let stays = [
            stay(A, -600, 0),
            stay(B, 5, 5),
            stay(A, 10, 10),
            stay(B, 15, 20),
        ];
        let dispute = judged(&[], &stays).expect("a conflict");
        assert_eq!(dispute.why, Why::ChangedHands);
        assert_eq!(macs(&dispute), [B, A], "both, the newest first");
        let flapping = dispute.flapping.expect("how it goes back and forth");
        assert_eq!(flapping.changes, 3);
        assert_eq!(flapping.last_change_at, after(15));

        // Back within the hour is enough; after longer, the laptop was away
        // and somebody else had its address meanwhile.
        assert!(judged(&[], &[stay(A, -600, 0), stay(B, 10, 40), stay(A, 50, 55)]).is_some());
        assert_eq!(
            judged(
                &[],
                &[stay(A, -600, 0), stay(B, 10, 100), stay(A, 110, 115)]
            ),
            None
        );
    }

    #[test]
    fn a_conflict_is_over_when_the_table_has_shown_one_holder_for_an_hour() {
        let until = |last: i64| [stay(A, -600, 0), stay(B, 5, 5), stay(A, 10, last)];
        assert!(judged(&[], &until(69)).is_some());
        assert_eq!(judged(&[], &until(71)), None);
        // However often it went back and forth before that.
        let often = |last: i64| {
            [
                stay(A, -600, 0),
                stay(B, 5, 5),
                stay(A, 10, 10),
                stay(B, 15, 15),
                stay(A, 20, last),
            ]
        };
        assert!(judged(&[], &often(79)).is_some());
        assert_eq!(judged(&[], &often(81)), None);
    }

    #[test]
    fn a_table_that_is_read_every_two_hours_shows_it_by_going_back_and_forth_twice() {
        let once = [stay(A, -600, 0), stay(B, 120, 120), stay(A, 240, 240)];
        assert_eq!(judged(&[], &once), None, "it may have been a day out");
        let twice = [
            stay(A, -600, 0),
            stay(B, 120, 120),
            stay(A, 240, 240),
            stay(B, 360, 360),
        ];
        let dispute = judged(&[], &twice).expect("a conflict");
        assert_eq!(macs(&dispute), [B, A]);
        // An hour of quiet is one reading here, and one reading is no quiet:
        // the sentence says how long this table takes.
        assert_eq!(dispute.flapping.map(|it| it.quiet_ms), Some(REMEMBERED_MS));
        assert_eq!(minutes(REMEMBERED_MS / MINUTE_MS), "4 hours");
    }

    #[test]
    fn two_routers_that_heard_from_two_hosts_at_the_same_time_make_a_conflict() {
        let sightings = [entry("DS1", A, -30, 60), entry("DS2", B, -30, 60)];
        let dispute = judged(&sightings, &[]).expect("a conflict");
        assert_eq!(dispute.why, Why::Answered);
        assert_eq!(dispute.sides.len(), 2);

        // Without ages nobody can say which of the two is a memory, unless
        // both have been there for longer than an entry is kept.
        let ageless = |sighting: &Observation, from: i64| Observation {
            answered_at: None,
            first_seen: after(from),
            ..sighting.clone()
        };
        assert_eq!(
            judged(
                &[ageless(&sightings[0], -30), ageless(&sightings[1], 45)],
                &[]
            ),
            None
        );
        assert!(
            judged(
                &[ageless(&sightings[0], -30), ageless(&sightings[1], -30)],
                &[]
            )
            .is_some()
        );
        // An entry somebody typed in answers for nobody.
        let typed_in = Observation {
            fixed: true,
            ..sightings[1].clone()
        };
        assert_eq!(judged(&[sightings[0].clone(), typed_in], &[]), None);
    }

    #[test]
    fn an_address_configured_on_two_devices_is_a_conflict_unless_it_is_shared() {
        let two = [configured("SW1", A, -60, 60), configured("SW2", B, -60, 55)];
        let dispute = judged(&two, &[]).expect("a conflict");
        assert_eq!(dispute.why, Why::Configured);
        assert_eq!(dispute.sides.len(), 2);

        // Two routers that share it say so in their configuration.
        assert_eq!(judged_with(&two, &[], true, &BTreeMap::new()), None);
        // One MAC on both is the same gateway in two places.
        assert_eq!(
            judged(
                &[configured("SW1", A, -60, 60), configured("SW2", A, -60, 60)],
                &[]
            ),
            None
        );
        // Every router of an anycast service has it on a loopback.
        let loopback = |device: &str, mac: &str| Observation {
            interface: "Loopback1".into(),
            prefix_len: Some(32),
            ..configured(device, mac, -60, 60)
        };
        assert_eq!(judged(&[loopback("R1", ""), loopback("R2", "")], &[]), None);
        // On an interface that is shut down it is nobody's.
        let shut = Observation {
            admin_up: Some(false),
            ..two[1].clone()
        };
        assert_eq!(judged(&[two[0].clone(), shut], &[]), None);
    }

    #[test]
    fn a_device_that_was_entered_twice_is_one_holder() {
        let serials = |devices: &[(&str, &str)]| -> Same {
            Same::of(
                &devices
                    .iter()
                    .map(|(device, serial)| {
                        let plate = Nameplate::told(serial, "X-24", "sw1");
                        (device.to_string(), plate)
                    })
                    .collect(),
            )
        };
        let twice = [
            configured("SW1", "", -60, 50),
            configured("SW1 again", "", -60, 60),
        ];
        let one = serials(&[("SW1", "FOC1"), ("SW1 again", "FOC1")]);
        let judged = |sightings: &[Observation], same: &Same| {
            judged_as(sightings, &[], false, &owners(sightings), same)
        };
        assert_eq!(judged(&twice, &one), None);
        // Two numbers, or one that nobody knows, are two devices.
        let two = serials(&[("SW1", "FOC1"), ("SW1 again", "FOC2")]);
        assert!(judged(&twice, &two).is_some());
        assert!(judged(&twice, &serials(&[("SW1", "FOC1")])).is_some());

        // Somebody else with the address is a conflict, between two and not
        // between three, and the entry read last speaks for the one.
        let third = [&twice[..], &[configured("SW2", B, -60, 60)]].concat();
        let dispute = judged(&third, &one).expect("a conflict");
        let devices: BTreeSet<&str> = dispute
            .sides
            .iter()
            .map(|side| side.stay.device_id.as_str())
            .collect();
        assert_eq!(devices, BTreeSet::from(["SW1 again", "SW2"]));

        // Its own MAC in a neighbour's table is not a second holder either,
        // whichever of the entries the other one was read from.
        let heard = [configured("SW1", A, -60, 60), entry("R1", B, -60, 60)];
        let own = BTreeMap::from([(
            B.to_string(),
            Owner {
                device_id: "SW1 again".into(),
                device: "SW1 again".into(),
                interface: "Vlan10".into(),
                has_address: true,
                addresses: 2,
            },
        )]);
        assert_eq!(judged_as(&heard, &[], false, &own, &one), None);
        assert!(judged_as(&heard, &[], false, &own, &two).is_some());
    }

    #[test]
    fn an_address_that_moved_to_another_switch_is_no_conflict_until_the_old_one_is_read() {
        // SW1 was read in the morning; since then SW2 has the address, and it
        // is SW2's MAC that answers for it.
        let sightings = [
            configured("SW1", A, -600, -180),
            configured("SW2", B, -30, 60),
            entry("DS1", B, -20, 60),
        ];
        assert_eq!(judged(&sightings, &[]), None);
        // SW1 is read again and still has it: both say so now.
        let again = [
            configured("SW1", A, -600, 60),
            sightings[1].clone(),
            sightings[2].clone(),
        ];
        assert_eq!(
            judged(&again, &[]).map(|dispute| dispute.why),
            Some(Why::Configured)
        );
    }

    #[test]
    fn a_router_that_answers_for_the_hosts_behind_it_is_not_a_second_host() {
        let owner = |has_address: bool, addresses: u32| {
            BTreeMap::from([(
                C.to_string(),
                Owner {
                    device_id: "R9".into(),
                    device: "R9".into(),
                    interface: "ether1".into(),
                    has_address,
                    addresses,
                },
            )])
        };
        let sightings = [entry("DS1", A, -30, 60), entry("DS2", C, -30, 60)];
        assert_eq!(judged_with(&sightings, &[], false, &owner(false, 12)), None);
        // A printer of the inventory with one address of its own cannot be
        // answering for others.
        assert!(judged_with(&sightings, &[], false, &owner(false, 1)).is_some());
        // Neither can one that has this very address.
        assert!(judged_with(&sightings, &[], false, &owner(true, 12)).is_some());

        // Nobody manages the firewall, and its MAC answers for a whole crowd.
        let crowds = BTreeSet::from([C.to_string()]);
        let judged = |owners: &BTreeMap<String, Owner>, stays: &[Stay]| {
            judged_among(&sightings, stays, false, owners, &Same::default(), &crowds)
        };
        assert_eq!(judged(&BTreeMap::new(), &[]), None);
        assert_eq!(judged(&owner(false, 1), &[]), None);
        assert!(judged(&owner(true, 1), &[]).is_some());
        // Nor is it one where the host answers some of the time itself.
        let by_turns = [
            stay(A, -60, -40),
            stay(C, -35, -30),
            stay(A, -25, -20),
            stay(C, -15, 0),
        ];
        assert_eq!(judged(&BTreeMap::new(), &by_turns), None);
    }

    #[test]
    fn the_routers_of_one_group_share_an_address_and_a_host_that_takes_it_does_not() {
        let virtual_mac = "00000c07ac0a";
        let shared = [
            entry("SW1", virtual_mac, -60, 60),
            entry("SW2", virtual_mac, -60, 60),
        ];
        assert_eq!(judged_with(&shared, &[], true, &BTreeMap::new()), None);
        // Somebody typed the gateway's address into a printer.
        let printer = [shared[0].clone(), entry("SW2", A, -60, 60)];
        let dispute = judged_with(&printer, &[], true, &BTreeMap::new()).expect("a conflict");
        assert_eq!(dispute.why, Why::Answered);
        assert_eq!(dispute.sides.len(), 2);
    }

    #[test]
    fn a_conflict_that_was_put_aside_speaks_up_again_when_a_third_one_joins() {
        let side = |mac: &str| Involved {
            kind: "observation".into(),
            holder: Some(Holder {
                mac: Some(identity::colon(mac)),
                vendor: None,
                private_mac: false,
                shared_by: None,
                name: None,
                name_from: None,
                device_id: None,
                kind: ObservationKind::Arp,
                first_seen: 0,
                last_seen: 0,
                until: None,
                current: true,
                seen_by: Vec::new(),
                port: None,
                port_unknown: None,
            }),
            ..Involved::default()
        };
        let between = |macs: &[&str]| Conflict {
            involved: macs.iter().map(|mac| side(mac)).collect(),
            ..plain(
                duplicate_key("", "10.10.10.102"),
                ConflictKind::DuplicateIp,
                "",
                "10.10.10.102",
            )
        };
        let known = parties(&between(&[A, B]));
        assert!(parties(&between(&[B, A])).is_subset(&known), "the same two");
        assert!(!parties(&between(&[A, C])).is_subset(&known), "another one");
    }

    #[test]
    fn the_key_of_a_conflict_names_the_lab_and_so_does_not_meet_the_real_network() {
        assert_eq!(duplicate_key("", "10.1.1.1"), "ipam:duplicate_ip:10.1.1.1");
        assert_eq!(
            duplicate_key("lab:x3", "10.1.1.1"),
            "ipam:duplicate_ip:lab:x3:10.1.1.1"
        );
    }
}
