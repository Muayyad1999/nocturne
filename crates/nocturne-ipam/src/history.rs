//! Who had an address, from when until when, and who had it at one moment.
//!
//! The stays of [`crate::holders`] are what each router's table showed. Here
//! they become an answer to a person's question: one line a holder, however
//! many routers saw it, and for a moment in the past one of five answers. Two
//! of those matter most, because every other tool gives them as one: *nobody
//! had it* and *nobody was looking*.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use serde::Serialize;
use serde_json::json;

use crate::holders::{self, DAY_MS, Look, REMEMBERED_MS, Stay};
use crate::labs::Labs;
use crate::model::{Holder, LabName, ObservationKind, SeenBy, Settings};
use crate::net::Addr;
use crate::prefixes::{self, Entry};
use crate::{db, identity, sync};

/// Holders an answer lists when it is not told how many.
pub const LIMIT: usize = 50;

#[derive(Debug, Serialize)]
pub struct History {
    pub ip: String,
    pub scope: String,
    pub lab: Option<LabName>,
    pub prefix_id: Option<String>,
    pub cidr: Option<String>,
    /// Newest first, `total` of them before the list was cut.
    pub holders: Vec<Holder>,
    pub total: usize,
    /// An address that was in use before it was kept by whom.
    pub before: Option<Before>,
    /// Since when it is kept who had it: the first reading of a table that
    /// shows this address. `None` when none has ever been read.
    pub kept_since: Option<i64>,
    /// How many days it is kept.
    pub keep_days: u32,
    /// Since when it is kept of everybody. Before it, a device that made up
    /// its MAC and was there for less than a day is missing from this answer.
    /// `None` when none has been forgotten here.
    pub private_kept_since: Option<i64>,
    /// How many days those are kept.
    pub keep_private_days: u32,
    /// Whose tables tell who has this address.
    pub read_by: Vec<ReadBy>,
    pub at: Option<Moment>,
}

/// What an older version kept: in use from then until then, by nobody it
/// could name.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Before {
    pub from: i64,
    pub to: i64,
    pub device_id: String,
    pub device: String,
}

/// A device whose table shows this address, and when that table was read.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadBy {
    pub device_id: String,
    pub device: String,
    pub first: i64,
    pub last: i64,
    pub readings: u32,
}

/// What can be said about one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Somebody had it, and a table was being read that says so.
    Held,
    /// The reading before and the reading after say different things.
    Changing,
    /// Tables were being read, and none showed anybody.
    Nobody,
    /// No table that shows this address was read around that moment.
    NobodyLooking,
    /// From before anything was kept, or whoever it may have been is not kept
    /// for that long.
    NotKept,
}

#[derive(Clone, Debug, Serialize)]
pub struct Moment {
    pub at: i64,
    pub state: State,
    /// Who had it. For `changing`: who had it in the reading before, and
    /// nobody when it was free then.
    pub holders: Vec<Holder>,
    /// The last one known before that moment and the first one after it,
    /// where the answer is not simply somebody.
    pub before: Option<Holder>,
    pub after: Option<Holder>,
    /// The readings on both sides of a gap.
    pub read_before: Option<i64>,
    pub read_after: Option<i64>,
    /// One sentence, with no time in it: the times are the fields.
    pub detail: String,
}

/// The history of one address.
pub fn of(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    scope: &str,
    address: &Addr,
    at: Option<i64>,
    limit: usize,
) -> AppResult<History> {
    let store = app.store();
    let now = now_ms();
    if let Some(at) = at
        && at > now
    {
        return Err(AppError::invalid(
            "that moment has not come yet: nobody knows who will have it",
        )
        .with_details(json!({"field": "at"})));
    }
    let entry = prefixes::containing(entries, scope, address);
    let (named, unnamed): (Vec<Stay>, Vec<Stay>) = holders::stays_of(store, scope, address)?
        .into_iter()
        .partition(|stay| stay.kind.is_some());

    // Whose tables would show a host with this address: whoever has shown one
    // on it, and every router with a foot in the block.
    let mut devices: BTreeSet<String> = named.iter().map(|stay| stay.device_id.clone()).collect();
    if let Some(entry) = entry {
        devices.extend(
            db::interfaces_in(store, scope, &entry.net, 200)?
                .into_iter()
                .map(|sighting| sighting.device_id),
        );
    }
    let looks = holders::looks_of(store, &devices.into_iter().collect::<Vec<_>>())?;

    let groups = together(&named);
    let mut listed: Vec<Holder> = groups
        .iter()
        .map(|group| one_holder(app, group))
        .collect::<AppResult<_>>()?;
    listed.sort_by_key(|holder| std::cmp::Reverse((holder.current, holder.last_seen)));
    let total = listed.len();
    listed.truncate(limit.clamp(1, 500));

    let before = unnamed
        .iter()
        .min_by_key(|stay| stay.first_seen)
        .map(|stay| Before {
            from: stay.first_seen,
            to: unnamed
                .iter()
                .map(|stay| stay.last_seen)
                .max()
                .unwrap_or(stay.last_seen),
            device_id: stay.device_id.clone(),
            device: stay.device.clone(),
        });
    // A lab's MACs are all private, and all kept. So is everybody on an
    // address with a record, from the day somebody wrote it down.
    let private_floor = if scope.is_empty() {
        let documented = db::record(store, scope, &address.text)?;
        sync::private_forgotten_before(app)?.map(|floor| match documented {
            Some(record) => floor.min(record.created_at),
            None => floor,
        })
    } else {
        None
    };
    let forgotten = sync::forgotten_before(app)?;
    let at = match at {
        Some(at) => Some(moment(
            app,
            at,
            &named,
            before.as_ref(),
            &looks,
            &Forgotten {
                everybody: forgotten.is_some_and(|floor| at < floor),
                private: private_floor.is_some_and(|floor| at < floor),
            },
            settings,
        )?),
        None => None,
    };
    Ok(History {
        ip: address.text.clone(),
        scope: scope.to_string(),
        lab: Labs::load(app)?.of(scope),
        prefix_id: entry.map(|entry| entry.prefix.id.clone()),
        cidr: entry.map(|entry| entry.prefix.cidr.clone()),
        holders: listed,
        total,
        before,
        kept_since: looks.iter().map(|look| look.from).min().map(|first| {
            let kept = now - i64::from(settings.keep_holders_days) * DAY_MS;
            first.max(kept).max(forgotten.unwrap_or(kept))
        }),
        keep_days: settings.keep_holders_days,
        private_kept_since: private_floor,
        keep_private_days: settings.keep_private_days,
        read_by: read_by(&looks),
        at,
    })
}

/// The tables that show hosts, one line a device.
fn read_by(looks: &[Look]) -> Vec<ReadBy> {
    let mut readers: BTreeMap<&str, ReadBy> = BTreeMap::new();
    for look in looks.iter().filter(|look| shows_hosts(look)) {
        let reader = readers.entry(&look.device_id).or_insert_with(|| ReadBy {
            device_id: look.device_id.clone(),
            device: look.device.clone(),
            first: look.from,
            last: look.to,
            readings: 0,
        });
        reader.first = reader.first.min(look.from);
        if look.to >= reader.last {
            reader.last = look.to;
            reader.device.clone_from(&look.device);
        }
        reader.readings = reader.readings.saturating_add(look.readings);
    }
    let mut readers: Vec<ReadBy> = readers.into_values().collect();
    readers.sort_by(|a, b| a.device.cmp(&b.device));
    readers
}

/// An interface table says what one device has; only an ARP table says who
/// else is there.
fn shows_hosts(look: &Look) -> bool {
    look.kind == ObservationKind::Arp.as_str()
}

/// What makes two stays the same holder: the MAC, or the device where no MAC
/// is known.
fn identity_of(stay: &Stay) -> &str {
    if stay.mac.is_empty() {
        &stay.device_id
    } else {
        &stay.mac
    }
}

/// The stays of one holder in one go: seen by several routers, or missing
/// from a reading or two with nobody else in between.
fn together(stays: &[Stay]) -> Vec<Vec<&Stay>> {
    let mut sorted: Vec<&Stay> = stays.iter().collect();
    sorted.sort_by_key(|stay| (stay.first_seen, stay.last_seen));
    let mut groups: Vec<Vec<&Stay>> = Vec::new();
    for stay in sorted {
        let last_of = |group: &Vec<&Stay>| group.iter().map(|stay| stay.last_seen).max();
        let joined = groups
            .iter()
            .rposition(|group| identity_of(group[0]) == identity_of(stay))
            .filter(|at| {
                let left_at = last_of(&groups[*at]).unwrap_or(i64::MIN);
                stay.first_seen <= left_at
                    || (stay.first_seen - left_at <= REMEMBERED_MS
                        && !stays.iter().any(|other| {
                            identity_of(other) != identity_of(stay)
                                && other.last_seen > left_at
                                && other.first_seen < stay.first_seen
                        }))
            });
        match joined {
            Some(at) => groups[at].push(stay),
            None => groups.push(vec![stay]),
        }
    }
    groups
}

/// The stays of one holder as that holder.
fn one_holder(app: &App, stays: &[&Stay]) -> AppResult<Holder> {
    // The one that says most: configured beats answered, and newer beats older.
    let best = stays
        .iter()
        .max_by_key(|stay| {
            (
                stay.kind == Some(ObservationKind::Interface),
                stay.open,
                stay.last_seen,
            )
        })
        .ok_or_else(|| AppError::internal("a holder without a stay"))?;
    let mut holder = identity::holder(app.store(), best)?;
    holder.first_seen = stays
        .iter()
        .map(|stay| stay.first_seen)
        .min()
        .unwrap_or(holder.first_seen);
    holder.last_seen = stays
        .iter()
        .map(|stay| stay.last_seen)
        .max()
        .unwrap_or(holder.last_seen);
    holder.current = stays.iter().any(|stay| stay.open);
    holder.until = if holder.current {
        None
    } else {
        // The first word that it was gone, from whoever looked after the last
        // that it was there.
        stays
            .iter()
            .filter_map(|stay| stay.until)
            .filter(|until| *until > holder.last_seen)
            .min()
    };
    holder.seen_by = stays
        .iter()
        .map(|stay| SeenBy {
            device_id: stay.device_id.clone(),
            device: stay.device.clone(),
            interface: stay.interface.clone(),
            kind: stay.kind.unwrap_or(ObservationKind::Arp),
            first_seen: stay.first_seen,
            last_seen: stay.last_seen,
            until: stay.until,
            current: stay.open,
        })
        .collect();
    holder
        .seen_by
        .sort_by_key(|seen| std::cmp::Reverse((seen.current, seen.last_seen)));
    Ok(holder)
}

/// One holder a MAC, from the stays that matter for one moment.
fn holders_among<'a>(
    app: &App,
    stays: impl IntoIterator<Item = &'a Stay>,
) -> AppResult<Vec<Holder>> {
    let mut groups: BTreeMap<&str, Vec<&Stay>> = BTreeMap::new();
    for stay in stays {
        groups.entry(identity_of(stay)).or_default().push(stay);
    }
    groups
        .into_values()
        .map(|group| one_holder(app, &group))
        .collect()
}

/// Who is missing from what is known about one moment, because it is too long
/// ago.
struct Forgotten {
    everybody: bool,
    private: bool,
}

fn moment(
    app: &App,
    at: i64,
    stays: &[Stay],
    before_us: Option<&Before>,
    looks: &[Look],
    forgotten: &Forgotten,
    settings: &Settings,
) -> AppResult<Moment> {
    let covers = |look: &&Look| look.from <= at && at <= look.to;
    let read_then = |stay: &Stay| {
        looks.iter().filter(covers).any(|look| {
            look.device_id == stay.device_id
                && stay.kind.map(ObservationKind::as_str) == Some(look.kind.as_str())
        })
    };
    let mut answer = Moment {
        at,
        state: State::Held,
        holders: Vec::new(),
        before: None,
        after: None,
        read_before: None,
        read_after: None,
        detail: String::new(),
    };

    // ------------------------------------------------------------- somebody
    let had_it = |stay: &&Stay| stay.first_seen <= at && at <= stay.last_seen;
    answer.holders = holders_among(app, stays.iter().filter(had_it).filter(|s| read_then(s)))?;
    if !answer.holders.is_empty() {
        let names: Vec<String> = answer.holders.iter().map(identity::label).collect();
        answer.detail = match names.as_slice() {
            [name] => format!("{name} had it"),
            names => format!("{} holders at once: {}", names.len(), names.join(", ")),
        };
        return Ok(answer);
    }
    if forgotten.everybody {
        answer.state = State::NotKept;
        answer.detail = format!(
            "That is longer ago than it is kept who had an address. How long is the setting \
             keep_holders_days of the address plan, {} days now",
            settings.keep_holders_days
        );
        return Ok(answer);
    }

    // -------------------------------------------------- between two readings
    let leaving: Vec<&Stay> = stays
        .iter()
        .filter(|stay| stay.last_seen < at && stay.until.is_some_and(|until| at < until))
        .filter(|stay| read_then(stay))
        .collect();
    let next_reading = leaving.iter().filter_map(|stay| stay.until).max();
    // Somebody who came to an address that was free has nobody leaving before
    // them, and the minute they came is as unknown.
    let coming: Vec<&Stay> = stays
        .iter()
        .filter(|stay| stay.first_seen > at)
        .filter(|stay| {
            next_reading.is_some_and(|next| stay.first_seen <= next)
                || stay.absent_at.is_some_and(|absent| absent < at)
        })
        .filter(|stay| read_then(stay))
        .collect();
    if !leaving.is_empty() || !coming.is_empty() {
        answer.state = State::Changing;
        answer.after = holders_among(app, coming)?
            .into_iter()
            .min_by_key(|holder| holder.first_seen);
        answer.holders = holders_among(app, leaving)?;
        let had: Vec<String> = answer.holders.iter().map(identity::label).collect();
        answer.detail = format!(
            "Between two readings: {} in the one before, {} in the one after",
            if had.is_empty() {
                "nobody".to_string()
            } else {
                had.join(" and ")
            },
            answer
                .after
                .as_ref()
                .map(identity::label)
                .unwrap_or_else(|| "nobody".to_string())
        );
        if forgotten.private && (answer.holders.is_empty() || answer.after.is_none()) {
            answer.detail.push_str(". ");
            answer.detail.push_str(&forgotten_text(settings));
        }
        return Ok(answer);
    }

    // The neighbours of that moment. A holder that was there on both sides of
    // a gap is both of them.
    let earlier = stays
        .iter()
        .filter(|stay| stay.first_seen <= at)
        .max_by_key(|stay| (stay.last_seen, stay.first_seen));
    let later = stays
        .iter()
        .filter(|stay| stay.last_seen >= at)
        .min_by_key(|stay| (stay.first_seen.max(at), stay.first_seen));
    let named = |stay: Option<&Stay>| -> AppResult<Option<Holder>> {
        stay.map(|stay| one_holder(app, &[stay])).transpose()
    };
    answer.before = named(earlier)?;
    answer.after = named(later)?;

    // The one who would know was not looking, though somebody else was: the
    // table of a second router says nothing about a host only the first sees.
    let of_hosts: Vec<&Look> = looks.iter().filter(|look| shows_hosts(look)).collect();
    let blind = [earlier, later].into_iter().flatten().find(|stay| {
        let of = || {
            of_hosts
                .iter()
                .filter(|look| look.device_id == stay.device_id)
        };
        !of().any(covers) && of().any(|look| look.to < at) && of().any(|look| look.from > at)
    });

    // --------------------------------------------------------------- nobody
    if blind.is_none() && of_hosts.iter().any(covers) {
        // "Nobody" is for when that is known. Somebody is asked months later
        // whose phone it was, and the phone may have been struck off since.
        if forgotten.private {
            answer.state = State::NotKept;
            answer.detail = format!(
                "Nobody who is still on record. {}",
                forgotten_text(settings)
            );
        } else {
            answer.state = State::Nobody;
            answer.detail = "The tables read around that time show nobody on it".to_string();
        }
        return Ok(answer);
    }

    // ------------------------------------------------------ nobody was looking
    let table = || {
        of_hosts
            .iter()
            .filter(|look| blind.is_none_or(|stay| look.device_id == stay.device_id))
    };
    answer.read_before = table().map(|look| look.to).filter(|to| *to < at).max();
    answer.read_after = table()
        .map(|look| look.from)
        .filter(|from| *from > at)
        .min();
    if answer.read_before.is_none() && answer.before.is_none() {
        answer.state = State::NotKept;
        answer.detail = match before_us {
            Some(before) if before.from <= at && at <= before.to => {
                "It was in use then, and it was not kept by whom".to_string()
            }
            _ if answer.read_after.is_none() => {
                "No table that shows this address has ever been read".to_string()
            }
            _ => "That is before the first reading that is kept".to_string(),
        };
        return Ok(answer);
    }
    answer.state = State::NobodyLooking;
    answer.detail = match (&answer.before, &answer.after, answer.read_after, blind) {
        // Not a gap: nobody has looked since.
        (Some(before), None, None, _) if before.current => format!(
            "That is after the last reading, which shows {}",
            identity::label(before)
        ),
        (Some(before), None, None, _) => format!(
            "That is after the last reading. The last one known is {}",
            identity::label(before)
        ),
        (None, None, None, _) => "That is after the last reading, which shows nobody".to_string(),
        (before, after, _, blind) => {
            let who = match blind {
                Some(stay) => format!(
                    "the table of {}, which shows this address, was not read",
                    stay.device
                ),
                None => "no table that shows this address was read".to_string(),
            };
            let sides = match (before, after) {
                (Some(before), Some(after)) if before.mac == after.mac => {
                    format!(
                        ". {} had it in the reading before and in the one after",
                        identity::label(before)
                    )
                }
                (Some(before), Some(after)) => format!(
                    ". {} had it before, and {} after",
                    identity::label(before),
                    identity::label(after)
                ),
                (Some(before), None) => {
                    format!(". The last one known before is {}", identity::label(before))
                }
                (None, Some(after)) => {
                    format!(". The first one known after is {}", identity::label(after))
                }
                (None, None) => String::new(),
            };
            format!("Nobody was looking then: {who}{sides}")
        }
    };
    Ok(answer)
}

/// Who is missing from an answer about a day long gone, and what says so.
fn forgotten_text(settings: &Settings) -> String {
    format!(
        "A device that makes up its own MAC, as phones do, and was there for less than a day is \
         not kept for long: it may have been one of those. For how long is the setting \
         keep_private_days of the address plan, {} now",
        match settings.keep_private_days {
            1 => "1 day".to_string(),
            days => format!("{days} days"),
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net;

    fn stay(mac: &str, device: &str, from: i64, to: i64) -> Stay {
        Stay {
            scope: String::new(),
            kind: Some(ObservationKind::Arp),
            device_id: device.into(),
            device: device.into(),
            interface: "Vlan10".into(),
            address: net::addr("10.1.10.5").unwrap(),
            mac: mac.into(),
            first_seen: from,
            last_seen: to,
            until: None,
            absent_at: None,
            open: false,
        }
    }

    fn groups(stays: &[Stay]) -> Vec<(String, i64, i64)> {
        together(stays)
            .iter()
            .map(|group| {
                (
                    group[0].mac.clone(),
                    group.iter().map(|stay| stay.first_seen).min().unwrap(),
                    group.iter().map(|stay| stay.last_seen).max().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn one_mac_in_the_tables_of_two_routers_is_one_holder() {
        assert_eq!(
            groups(&[
                stay("aa", "R1", 0, 100),
                stay("aa", "R2", 20, 160),
                stay("bb", "R1", 200, 300),
            ]),
            [("aa".to_string(), 0, 160), ("bb".to_string(), 200, 300)]
        );
    }

    #[test]
    fn coming_back_after_somebody_else_is_a_second_time_and_not_the_first_going_on() {
        assert_eq!(
            groups(&[
                stay("aa", "R1", 0, 100),
                stay("bb", "R1", 110, 120),
                stay("aa", "R1", 130, 200),
            ])
            .len(),
            3
        );
        // Missing from a reading with nobody in between is not leaving.
        assert_eq!(
            groups(&[stay("aa", "R1", 0, 100), stay("aa", "R2", 130, 200)]),
            [("aa".to_string(), 0, 200)]
        );
        // Longer than a table remembers is.
        assert_eq!(
            groups(&[
                stay("aa", "R1", 0, 100),
                stay("aa", "R1", 101 + REMEMBERED_MS, 200 + REMEMBERED_MS)
            ])
            .len(),
            2
        );
    }
}
