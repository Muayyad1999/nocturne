//! What a block is, by the word of the stored configurations, and how full its
//! DHCP range is.
//!
//! Nobody keeps an address plan in which every range, VLAN and name server is
//! typed in, and nobody has to: the routers' configurations say all of it, and
//! they are stored ([`crate::handed`]). Three rules hold for what is shown.
//!
//! * **What a person typed wins**, and a configuration that says something
//!   else is shown beside it ([`crate::model::Filled`]).
//! * **Not known is not none.** A fact nobody says is absent. A range whose
//!   server has a configuration that is not read that far is not known, and
//!   its addresses are not called free.
//! * **How full is an estimate.** It counts who was seen in the ARP tables
//!   within the time of a lease, and says so. A machine that is switched off
//!   keeps its lease and is counted until that time is over; one that answers
//!   without a lease is counted too. Where a count of leases is read one day,
//!   it takes the estimate's place, and [`crate::model::FillBasis`] tells
//!   which of the two is shown.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::store::Store;
use nocturne_app::{App, AppResult};

use crate::conflicts::listed;
use crate::model::{
    Conflict, ConflictKind, DhcpRange, DhcpServed, Facts, Fill, FillBasis, FillMark, Filled,
    FilledFrom, Involved, Lease, LeaseFrom, Observation, ObservationKind, Otherwise, Prefix,
    ReadFrom, Relay, Settings, TakenBy, VlanFact, Within,
};
use crate::net::{self, Addr, Net};
use crate::prefixes::{self, Entry};
use crate::taken::{self, Claims};
use crate::{conflicts, db, holders, vlans};

/// How far back a sighting counts where the time of a lease is not known.
const A_DAY_S: u64 = 24 * 60 * 60;

/// A run of addresses, as numbers.
type Run = (u128, u128);

// ------------------------------------------------------------------ servers

/// A network a device hands out addresses in, with its edges as numbers.
#[derive(Clone, Debug)]
pub struct Server {
    pub net: Net,
    pub said: DhcpServed,
    /// `None`: from where to where is not known.
    pub runs: Option<Vec<Run>>,
}

impl Server {
    fn of(said: DhcpServed) -> Option<Server> {
        let net = net::net(&said.cidr).ok()?.net;
        let runs = said.ranges.as_ref().map(|ranges| runs_of(ranges));
        Some(Server { net, said, runs })
    }

    /// "the DHCP pool STAFF on DS1".
    pub fn called(&self) -> String {
        match &self.said.pool {
            Some(pool) => format!("the DHCP pool {pool} on {}", self.said.device),
            None => format!("the DHCP server on {}", self.said.device),
        }
    }

    fn read_from(&self) -> ReadFrom {
        ReadFrom {
            device_id: self.said.device_id.clone(),
            device: self.said.device.clone(),
            place: self.said.pool.clone().unwrap_or_default(),
            read_at: self.said.read_at,
        }
    }

    fn involved(&self) -> Involved {
        Involved {
            kind: "configuration".to_string(),
            device_id: Some(self.said.device_id.clone()),
            device: Some(self.said.device.clone()),
            interface: self.said.interface.clone(),
            cidr: Some(self.said.cidr.clone()),
            pool: self.said.pool.clone(),
            collected_at: Some(self.said.read_at),
            ..Involved::default()
        }
    }
}

fn runs_of(ranges: &[DhcpRange]) -> Vec<Run> {
    ranges
        .iter()
        .filter_map(|range| {
            let (start, end) = (net::addr(&range.start).ok()?, net::addr(&range.end).ok()?);
            (start.family == end.family).then_some((start.value, end.value))
        })
        .collect()
}

fn ranges_of(family: u8, runs: &[Run]) -> Vec<DhcpRange> {
    runs.iter()
        .map(|(from, to)| DhcpRange {
            start: net::text_of(family, *from),
            end: net::text_of(family, *to),
        })
        .collect()
}

/// The part of some runs inside a block.
fn clipped(runs: &[Run], block: &Net) -> Vec<Run> {
    runs.iter()
        .map(|(from, to)| ((*from).max(block.base), (*to).min(block.last())))
        .filter(|(from, to)| from <= to)
        .collect()
}

/// What hands out addresses in a block, or in a whole namespace.
#[derive(Clone, Debug, Default)]
pub struct Servers(Vec<Server>);

impl Servers {
    pub fn load(store: &Store, scope: &str, block: Option<&Net>) -> AppResult<Servers> {
        Ok(Servers(
            taken::dhcp_served(store, scope, block)?
                .into_iter()
                .filter_map(Server::of)
                .collect(),
        ))
    }

    /// Everything that is handed out, joined where it touches.
    pub fn joined(&self) -> Vec<Run> {
        taken::joined(
            self.0
                .iter()
                .flat_map(|server| server.runs.iter().flatten().copied())
                .collect(),
        )
    }

    /// Who hands out this address.
    pub fn of(&self, address: &Addr) -> impl Iterator<Item = &Server> {
        let (family, value) = (address.family, address.value);
        self.0.iter().filter(move |server| {
            server.net.family == family
                && server
                    .runs
                    .iter()
                    .flatten()
                    .any(|(from, to)| *from <= value && value <= *to)
        })
    }

    /// The networks whose range is not known: an address in one of them may be
    /// handed out to somebody, whatever nobody has seen.
    pub fn unknown(&self) -> Vec<DhcpServed> {
        self.0
            .iter()
            .filter(|server| server.runs.is_none())
            .map(|server| server.said.clone())
            .collect()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Server> {
        self.0.iter()
    }
}

/// The range a block is planned with.
pub fn planned(entry: &Entry) -> Option<Run> {
    runs_of(std::slice::from_ref(entry.prefix.dhcp.as_ref()?))
        .first()
        .copied()
}

/// Is this address handed out, by the plan of its block or by a server?
pub fn is_handed_out(entry: Option<&Entry>, servers: &Servers, address: &Addr) -> bool {
    let by_plan = entry
        .filter(|entry| entry.net.family == address.family)
        .and_then(planned)
        .is_some_and(|(from, to)| from <= address.value && address.value <= to);
    by_plan || servers.of(address).next().is_some()
}

/// The runs that are handed out in a block: by the plan of it and of every
/// block inside it, and by the servers.
pub fn handed_out(entries: &[Entry], entry: &Entry, servers: &Servers) -> Vec<Run> {
    let mut runs = servers.joined();
    runs.extend(prefixes::inside(entries, entry).filter_map(planned));
    clipped(&taken::joined(runs), &entry.net)
}

// --------------------------------------------------------- one network's book

/// Everything the facts of a block are made from, for a whole namespace.
pub struct Book {
    scope: String,
    servers: Vec<Server>,
    /// For each server, the block its network belongs to: the smallest that
    /// holds all of it.
    homes: Vec<Option<Entry>>,
    networks: Vec<(Net, Addr, crate::model::ConfiguredNetwork)>,
    /// The addresses interface tables show.
    interfaces: Vec<(Addr, Observation)>,
    /// The addresses several routers share.
    shared: Vec<(Addr, crate::model::Taken)>,
    /// The addresses kept for one client each.
    kept: Vec<Run>,
    /// When the ARP table of each device was last read.
    tables: BTreeMap<String, i64>,
}

impl Book {
    pub fn load(app: &App, scope: &str, entries: &[Entry]) -> AppResult<Book> {
        let store = app.store();
        let interfaces = db::interface_observations(store, scope)?;
        Book::with(app, scope, entries, interfaces)
    }

    /// The same where the interfaces were read already.
    pub fn with(
        app: &App,
        scope: &str,
        entries: &[Entry],
        interfaces: Vec<Observation>,
    ) -> AppResult<Book> {
        let store = app.store();
        let Servers(servers) = Servers::load(store, scope, None)?;
        let homes = servers
            .iter()
            .map(|server| prefixes::containing_net(entries, scope, &server.net).cloned())
            .collect();
        let claims = Claims::in_scope(store, scope)?.list();
        let first = |taken: &crate::model::Taken| net::addr(&taken.first).ok();
        Ok(Book {
            scope: scope.to_string(),
            servers,
            homes,
            networks: taken::networks(store, scope, None)?
                .into_iter()
                .filter_map(|found| {
                    Some((
                        net::net(&found.cidr).ok()?.net,
                        net::addr(&found.address).ok()?,
                        found,
                    ))
                })
                .collect(),
            interfaces: interfaces
                .into_iter()
                .filter(|sighting| !sighting.is_silent())
                .filter_map(|sighting| Some((net::addr(&sighting.ip).ok()?, sighting)))
                .collect(),
            kept: claims
                .iter()
                .filter(|taken| taken.why == TakenBy::DhcpReserved)
                .filter_map(|taken| first(taken).map(|at| (at.value, at.value)))
                .collect(),
            shared: claims
                .into_iter()
                .filter(crate::model::Taken::is_shared)
                .filter_map(|taken| Some((first(&taken)?, taken)))
                .collect(),
            tables: holders::newest_readings(store, ObservationKind::Arp)?,
        })
    }

    /// The servers of a block: those of its network, and those of a network it
    /// is a part of. What is handed out in a smaller network inside it says
    /// nothing about the block: see [`Book::within`].
    fn servers_of(&self, entry: &Entry) -> Vec<&Server> {
        self.servers
            .iter()
            .zip(&self.homes)
            .filter(|(server, home)| {
                if server.net == entry.net {
                    // Two sites may have a block of the same network each.
                    return home.as_ref().is_none_or(|home| {
                        home.net != server.net || home.prefix.id == entry.prefix.id
                    });
                }
                server.net.contains_net(&entry.net)
                    && server
                        .runs
                        .as_ref()
                        .is_none_or(|runs| !clipped(runs, &entry.net).is_empty())
            })
            .map(|(server, _)| server)
            .collect()
    }

    /// The networks inside a block that somebody hands out addresses in and
    /// nobody has made a block of, each as the block it would be. A plan that
    /// says no more than "10.20.0.0/16: HQ" has all of them in there, and a
    /// full one must not be hidden by the room in the others.
    fn within(&self, entry: &Entry) -> Vec<Entry> {
        let mut found: Vec<Entry> = Vec::new();
        for (server, home) in self.servers.iter().zip(&self.homes) {
            let here = home
                .as_ref()
                .is_some_and(|home| home.prefix.id == entry.prefix.id);
            if !here || server.net == entry.net || found.iter().any(|one| one.net == server.net) {
                continue;
            }
            found.push(Entry {
                prefix: Prefix {
                    cidr: server.said.cidr.clone(),
                    site: entry.prefix.site.clone(),
                    dhcp_alert_pct: entry.prefix.dhcp_alert_pct,
                    ..Prefix::default()
                },
                net: server.net.clone(),
                scope: entry.scope.clone(),
                parent_id: Some(entry.prefix.id.clone()),
                depth: entry.depth + 1,
                children: 0,
            });
        }
        found.sort_by_key(|one| one.net.base);
        found
    }

    /// Is this the block somebody has to hear about when the range is full? A
    /// part of a network says it in the network's own block.
    fn answers_for(&self, entry: &Entry) -> bool {
        entry.prefix.dhcp.is_some()
            || self.servers.iter().zip(&self.homes).any(|(server, home)| {
                server.net == entry.net
                    && home
                        .as_ref()
                        .is_some_and(|home| home.prefix.id == entry.prefix.id)
            })
    }

    /// What is handed out in a block by its servers: `None` when there is no
    /// server, or none whose range is known.
    fn configured_range(&self, servers: &[&Server], block: &Net) -> Option<Vec<Run>> {
        let known: Vec<&Vec<Run>> = servers
            .iter()
            .filter_map(|server| server.runs.as_ref())
            .collect();
        (!known.is_empty()).then(|| {
            let all = known.into_iter().flatten().copied().collect();
            clipped(&taken::joined(all), block)
        })
    }

    /// Two ranges that differ in nothing but addresses a router has itself:
    /// whoever writes ".1 to .254" means the same thing as the server.
    fn same_range(&self, one: &[Run], other: &[Run], block: &Net) -> bool {
        let own: BTreeSet<u128> = self
            .networks
            .iter()
            .map(|(_, address, _)| address)
            .chain(self.interfaces.iter().map(|(address, _)| address))
            .chain(self.shared.iter().map(|(address, _)| address))
            .filter(|address| block.contains_addr(address))
            .map(|address| address.value)
            .collect();
        let only_own = |left: &[Run], right: &[Run]| {
            subtract(left, right).iter().all(|(from, to)| {
                let size = to - from + 1;
                size <= own.len() as u128 && own.range(from..=to).count() as u128 == size
            })
        };
        only_own(one, other) && only_own(other, one)
    }

    /// The devices whose ARP table shows who is in a block: the router in front
    /// of it, or, where nobody knows which that is, whoever has an address in
    /// it. Each with its name and when that table was read.
    ///
    /// The router of a *part* of a network has its address elsewhere in that
    /// network, so the whole of it counts as "in it".
    fn readers(&self, entry: &Entry, servers: &[&Server]) -> BTreeMap<&str, (&str, Option<i64>)> {
        let mut inside: BTreeMap<&str, &str> = BTreeMap::new();
        let mut routers: BTreeSet<&str> = BTreeSet::new();
        let around = self
            .networks
            .iter()
            .map(|(net, _, _)| net)
            .chain(servers.iter().map(|server| &server.net))
            .filter(|net| net.contains_net(&entry.net))
            .max_by_key(|net| net.len)
            .unwrap_or(&entry.net);
        let in_it = |address: &Addr| around.contains_addr(address);
        let gateway = entry.prefix.gateway.as_deref();
        let is_gateway = |ip: &str| {
            gateway == Some(ip)
                || servers
                    .iter()
                    .any(|server| server.said.gateways.iter().any(|one| one == ip))
        };
        for (_, address, found) in &self.networks {
            if found.shut || !in_it(address) {
                continue;
            }
            inside.insert(&found.device_id, &found.device);
            if !found.relays.is_empty() || is_gateway(&address.text) {
                routers.insert(&found.device_id);
            }
        }
        for (address, sighting) in &self.interfaces {
            if !in_it(address) {
                continue;
            }
            inside.insert(&sighting.device_id, &sighting.device);
            if is_gateway(&address.text) {
                routers.insert(&sighting.device_id);
            }
        }
        for (address, taken) in &self.shared {
            if in_it(address)
                && let Some(device_id) = &taken.device_id
            {
                routers.insert(device_id);
            }
        }
        routers.extend(
            servers
                .iter()
                .map(|server| server.said.device_id.as_str())
                .filter(|device_id| inside.contains_key(device_id)),
        );
        inside
            .into_iter()
            .filter(|(device_id, _)| routers.is_empty() || routers.contains(device_id))
            .map(|(device_id, device)| (device_id, (device, self.tables.get(device_id).copied())))
            .collect()
    }

    /// How full the range of a block is, if it has one that is known.
    pub fn fill(
        &self,
        store: &Store,
        settings: &Settings,
        entry: &Entry,
    ) -> AppResult<Option<Fill>> {
        let servers = self.servers_of(entry);
        let runs = match planned(entry) {
            Some(run) => vec![run],
            None => self
                .configured_range(&servers, &entry.net)
                .unwrap_or_default(),
        };
        let size: u128 = runs.iter().map(|(from, to)| to - from + 1).sum();
        if size == 0 {
            return Ok(None);
        }
        let lease = longest_lease(&servers);
        let readers = self.readers(entry, &servers);
        let read: Vec<(&str, i64)> = readers
            .values()
            .filter_map(|(device, at)| at.map(|at| (*device, at)))
            .collect();
        let as_of = read.iter().map(|(_, at)| *at).max();
        let mut names: Vec<String> = read.iter().map(|(device, _)| device.to_string()).collect();
        names.sort();
        names.dedup();

        // Counted back from the newest table and not from today: a table of
        // last week says who was there last week.
        let window_s = lease.seconds;
        let family = entry.net.family;
        let mut seen: BTreeSet<u128> = BTreeSet::new();
        if let Some(as_of) = as_of {
            let floor = window_s.map_or(i64::MIN, |window| {
                as_of.saturating_sub(
                    i64::try_from(window)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(1000),
                )
            });
            for (from, to) in &runs {
                seen.extend(db::heard_between(
                    store,
                    &self.scope,
                    family,
                    (*from, *to),
                    floor,
                )?);
            }
        }
        let kept: BTreeSet<u128> = self
            .kept
            .iter()
            .map(|(at, _)| *at)
            .filter(|at| !seen.contains(at) && runs.iter().any(|(from, to)| from <= at && at <= to))
            .collect();
        let size = u64::try_from(size).unwrap_or(u64::MAX);
        let (count, kept) = (
            u32::try_from(seen.len()).unwrap_or(u32::MAX),
            u32::try_from(kept.len()).unwrap_or(u32::MAX),
        );
        let unknown = as_of.is_none().then(|| {
            let mut whose: Vec<&str> = readers.values().map(|(device, _)| *device).collect();
            whose.sort_unstable();
            whose.dedup();
            match whose.as_slice() {
                [] => "no router of this block is known whose ARP table would show it".to_string(),
                [one] => format!("the ARP table of {one} was never read"),
                many => format!("the ARP tables of {} were never read", listed(many)),
            }
        });
        let used = u64::from(count) + u64::from(kept);
        let pct = as_of.map(|_| (used as f64 / size as f64 * 100.0) as f32);
        let says = match &unknown {
            Some(why) => format!("How full it is is not known: {why}"),
            None => {
                let kept_text = if kept == 0 {
                    String::new()
                } else {
                    format!(" and {kept} kept for a client each")
                };
                let end = if used >= size {
                    ": nobody new will get an address"
                } else {
                    ""
                };
                format!("{count} of {size} seen in use{kept_text}{end}")
            }
        };
        let whose: Vec<&str> = names.iter().map(String::as_str).collect();
        Ok(Some(Fill {
            size,
            seen: as_of.map(|_| count),
            kept,
            pct,
            basis: FillBasis::Arp,
            window_s,
            lease: lease.from,
            as_of,
            estimate: estimate(&whose, lease, settings),
            tables_of: names,
            unknown,
            says,
            limit_pct: limit_of(entry, settings),
        }))
    }

    /// As much of [`Book::fill`] as a row of the tree shows. A network in there
    /// that is running out goes before the block's own range that is not: it
    /// has no row of its own to say so.
    pub fn mark(
        &self,
        store: &Store,
        settings: &Settings,
        entry: &Entry,
    ) -> AppResult<Option<FillMark>> {
        let mark = |entry: &Entry, of: &str| -> AppResult<Option<FillMark>> {
            Ok(self.fill(store, settings, entry)?.and_then(|fill| {
                let pct = fill.pct?;
                Some(FillMark {
                    pct,
                    over: fill.limit_pct.is_some_and(|limit| pct >= f32::from(limit)),
                    says: format!("{of}{}", fill.says),
                })
            }))
        };
        let own = mark(entry, "")?;
        if own.as_ref().is_some_and(|own| own.over) {
            return Ok(own);
        }
        let mut worst: Option<FillMark> = None;
        for inner in self.within(entry) {
            let found = mark(&inner, &format!("{}: ", inner.prefix.cidr))?;
            if let Some(found) = found.filter(|found| found.over)
                && worst.as_ref().is_none_or(|worst| found.pct > worst.pct)
            {
                worst = Some(found);
            }
        }
        Ok(worst.or(own))
    }
}

/// At how many percent a block's range counts as full. `None`: never.
fn limit_of(entry: &Entry, settings: &Settings) -> Option<u8> {
    let setting = u8::try_from(settings.dhcp_full_pct.min(100)).unwrap_or(100);
    let limit = entry.prefix.dhcp_alert_pct.unwrap_or(setting);
    (limit > 0).then_some(limit.min(100))
}

/// An address stays given away for as long as the longest of the leases.
fn longest_lease(servers: &[&Server]) -> Lease {
    let leases: Vec<Lease> = servers.iter().map(|server| server.said.lease).collect();
    if leases.iter().any(|lease| lease.from == LeaseFrom::Endless) {
        return Lease::ENDLESS;
    }
    leases
        .into_iter()
        .filter(|lease| lease.seconds.is_some())
        .max_by_key(|lease| lease.seconds)
        .unwrap_or(Lease {
            seconds: Some(A_DAY_S),
            from: LeaseFrom::NotRead,
        })
}

fn estimate(tables: &[&str], lease: Lease, settings: &Settings) -> String {
    let whose = match tables {
        [] => "ARP tables".to_string(),
        [one] => format!("the ARP table of {one}"),
        many => format!("the ARP tables of {}", listed(many)),
    };
    let window = lease.seconds.map(spelled).unwrap_or_default();
    let counted = match lease.from {
        LeaseFrom::Stated => {
            format!("whoever was there in the last {window}, which is how long a lease lasts")
        }
        LeaseFrom::Usual => format!(
            "whoever was there in the last {window}, which is how long a lease lasts when nothing \
             else is configured"
        ),
        LeaseFrom::NotRead => format!(
            "whoever was there in the last {window}; how long a lease really lasts is not known"
        ),
        LeaseFrom::Endless => format!(
            "whoever was there in the last {} days; a lease never ends here",
            settings.arp_stale_days
        ),
    };
    format!("An estimate from {whose}: {counted}. The leases themselves are not read.")
}

/// A time in the largest unit it is a whole number of.
fn spelled(seconds: u64) -> String {
    let (count, unit) = if seconds > A_DAY_S && seconds.is_multiple_of(A_DAY_S) {
        (seconds / A_DAY_S, "day")
    } else if seconds >= 60 * 60 && seconds.is_multiple_of(60 * 60) {
        (seconds / (60 * 60), "hour")
    } else if seconds >= 60 {
        (seconds.div_ceil(60), "minute")
    } else {
        (seconds, "second")
    };
    match count {
        1 => unit.to_string(),
        count => format!("{count} {unit}s"),
    }
}

/// What is left of some joined runs without what others cover.
fn subtract(runs: &[Run], without: &[Run]) -> Vec<Run> {
    let mut left = Vec::new();
    for (from, to) in runs {
        let mut cursor = Some(*from);
        for (hole_from, hole_to) in without {
            let Some(at) = cursor.filter(|at| at <= to) else {
                break;
            };
            if *hole_to < at || hole_from > to {
                continue;
            }
            if *hole_from > at {
                left.push((at, hole_from - 1));
            }
            cursor = hole_to.checked_add(1);
        }
        if let Some(at) = cursor.filter(|at| at <= to) {
            left.push((at, *to));
        }
    }
    left
}

// -------------------------------------------------------------------- facts

/// Put what somebody typed and what the configurations say together. The
/// typed value wins; without one, what most of them say does.
fn filled<T: Clone + PartialEq>(
    typed: Option<T>,
    said: Vec<(T, ReadFrom)>,
    agrees: impl Fn(&T, &T) -> bool,
) -> Option<Filled<T>> {
    let mut groups: Vec<Otherwise<T>> = Vec::new();
    for (value, source) in said {
        match groups.iter_mut().find(|group| group.value == value) {
            Some(group) => group.read_from.push(source),
            None => groups.push(Otherwise {
                value,
                read_from: vec![source],
            }),
        }
    }
    if let Some(value) = typed {
        let (same, differs): (Vec<_>, Vec<_>) = groups
            .into_iter()
            .partition(|group| agrees(&value, &group.value));
        return Some(Filled {
            value,
            from: FilledFrom::Plan,
            read_from: same.into_iter().flat_map(|group| group.read_from).collect(),
            differs,
        });
    }
    // The first of the largest: two routers are in address-plan order.
    let most = groups.iter().map(|group| group.read_from.len()).max()?;
    let at = groups
        .iter()
        .position(|group| group.read_from.len() == most)?;
    let Otherwise { value, read_from } = groups.remove(at);
    Some(Filled {
        value,
        from: FilledFrom::Configuration,
        read_from,
        differs: groups,
    })
}

/// Everything known about a block besides its addresses.
pub fn facts(app: &App, settings: &Settings, entries: &[Entry], entry: &Entry) -> AppResult<Facts> {
    let store = app.store();
    let book = Book::load(app, &entry.scope, entries)?;
    let servers = book.servers_of(entry);
    let prefix = &entry.prefix;
    let all_servers = || servers.iter().map(|server| server.read_from()).collect();

    // ------------------------------------------------------------- the range
    // Two servers that hand out half a range each are one range, and no
    // contradiction.
    let configured = book.configured_range(&servers, &entry.net);
    let family = entry.net.family;
    let known_by: Vec<ReadFrom> = servers
        .iter()
        .filter(|server| server.runs.is_some())
        .map(|server| server.read_from())
        .collect();
    let range = match (planned(entry), &configured) {
        (Some(run), configured) => {
            let agrees = configured
                .as_ref()
                .is_some_and(|runs| book.same_range(&[run], runs, &entry.net));
            Some(Filled {
                value: ranges_of(family, &[run]),
                from: FilledFrom::Plan,
                read_from: if agrees { known_by.clone() } else { Vec::new() },
                differs: configured
                    .iter()
                    .filter(|_| !agrees)
                    .map(|runs| Otherwise {
                        value: ranges_of(family, runs),
                        read_from: known_by.clone(),
                    })
                    .collect(),
            })
        }
        (None, Some(runs)) => Some(Filled {
            value: ranges_of(family, runs),
            from: FilledFrom::Configuration,
            read_from: known_by,
            differs: Vec::new(),
        }),
        (None, None) => None,
    };

    // ----------------------------------------------------------- the gateway
    let mut told: Vec<(Vec<String>, ReadFrom)> = servers
        .iter()
        .filter(|server| !server.said.gateways.is_empty())
        .map(|server| (server.said.gateways.clone(), server.read_from()))
        .collect();
    if told.is_empty() {
        // Nobody hands one out. An address several routers share is one all the
        // same; what a single router has in the block may be just its own.
        let mut by_device: BTreeMap<&str, (Vec<String>, ReadFrom)> = BTreeMap::new();
        for (address, taken) in &book.shared {
            // That of a smaller network in here is the gateway of that one.
            let of_a_part = book.networks.iter().any(|(net, _, _)| {
                *net != entry.net && entry.net.contains_net(net) && net.contains_addr(address)
            });
            let here = entry.net.contains_addr(address) && !of_a_part;
            let (true, Some(device_id)) = (here, &taken.device_id) else {
                continue;
            };
            let (list, _) = by_device.entry(device_id).or_insert_with(|| {
                let source = ReadFrom {
                    device_id: device_id.clone(),
                    device: taken.device.clone().unwrap_or_default(),
                    place: taken.interface.clone().unwrap_or_default(),
                    read_at: taken.read_at.unwrap_or_default(),
                };
                (Vec::new(), source)
            });
            if !list.contains(&address.text) {
                list.push(address.text.clone());
            }
        }
        told = by_device.into_values().collect();
    }
    let gateway = filled(
        prefix.gateway.clone().map(|gateway| vec![gateway]),
        told,
        |typed, told| typed.iter().all(|gateway| told.contains(gateway)),
    );

    // -------------------------------------------------------------- the VLAN
    let here: Vec<&crate::model::ConfiguredNetwork> = book
        .networks
        .iter()
        .filter(|(net, _, _)| *net == entry.net)
        .map(|(_, _, found)| found)
        .collect();
    let vlan_said = here
        .iter()
        .filter_map(|found| {
            let source = ReadFrom {
                device_id: found.device_id.clone(),
                device: found.device.clone(),
                place: found.interface.clone(),
                read_at: found.read_at,
            };
            Some((found.vlan?, source))
        })
        .collect();
    let vlan = match filled(prefix.vlan_id, vlan_said, |a, b| a == b) {
        None => None,
        Some(vlan) => {
            let called = names_of_vlans(app, &entry.scope, prefix.site.as_deref(), &here)?;
            let fact = |vid: u16| VlanFact {
                vid,
                name: called.get(&vid).cloned(),
            };
            Some(Filled {
                value: fact(vlan.value),
                from: vlan.from,
                read_from: vlan.read_from,
                differs: vlan
                    .differs
                    .into_iter()
                    .map(|other| Otherwise {
                        value: fact(other.value),
                        read_from: other.read_from,
                    })
                    .collect(),
            })
        }
    };

    // ------------------------------------------------------ the name servers
    let dns = filled(
        Some(prefix.dns.clone()).filter(|dns| !dns.is_empty()),
        servers
            .iter()
            .filter(|server| !server.said.dns.is_empty())
            .map(|server| (server.said.dns.clone(), server.read_from()))
            .collect(),
        |typed, told| typed.iter().collect::<BTreeSet<_>>() == told.iter().collect::<BTreeSet<_>>(),
    );

    // ---------------------------------------------------------- who hands out
    let relays = relays_of(&book, entry);
    let serving: Vec<String> = servers
        .iter()
        .map(|server| match &server.said.pool {
            Some(pool) => format!("{} ({pool})", server.said.device),
            None => server.said.device.clone(),
        })
        .collect();
    let (who, sources): (Vec<String>, Vec<ReadFrom>) = if serving.is_empty() {
        let mut asked: Vec<String> = relays
            .iter()
            .map(|relay| match &relay.to_device {
                Some(device) => format!("{device} ({})", relay.to),
                None => relay.to.clone(),
            })
            .collect();
        asked.sort();
        asked.dedup();
        let sources = relays
            .iter()
            .map(|relay| ReadFrom {
                device_id: relay.device_id.clone(),
                device: relay.device.clone(),
                place: relay.interface.clone(),
                read_at: relay.read_at,
            })
            .collect();
        (asked, sources)
    } else {
        (serving, all_servers())
    };
    let who_text = listed(&who.iter().map(String::as_str).collect::<Vec<_>>());
    let typed_who = Some(prefix.served_by.trim().to_string()).filter(|who| !who.is_empty());
    let mentions = |typed: &String, _: &String| {
        // Free words: they agree when they name one of them.
        let typed = typed.to_lowercase();
        let by_server = servers.iter().any(|server| {
            typed.contains(&server.said.device.to_lowercase())
                || server
                    .said
                    .pool
                    .as_ref()
                    .is_some_and(|pool| typed.contains(&pool.to_lowercase()))
        });
        by_server
            || relays.iter().any(|relay| {
                typed.contains(&relay.to)
                    || relay
                        .to_device
                        .as_ref()
                        .is_some_and(|device| typed.contains(&device.to_lowercase()))
            })
    };
    let said_who = if who_text.is_empty() {
        Vec::new()
    } else {
        sources
            .into_iter()
            .map(|source| (who_text.clone(), source))
            .collect()
    };
    let served_by = filled(typed_who, said_who, mentions);

    let fill = book.fill(store, settings, entry)?;
    let mut within = Vec::new();
    for inner in book.within(entry) {
        let servers = book.servers_of(&inner);
        within.push(Within {
            cidr: inner.prefix.cidr.clone(),
            range: book
                .configured_range(&servers, &inner.net)
                .map(|runs| ranges_of(family, &runs)),
            servers: servers.iter().map(|server| server.said.clone()).collect(),
            fill: book.fill(store, settings, &inner)?,
        });
    }
    Ok(Facts {
        range,
        gateway,
        vlan,
        dns,
        served_by,
        servers: servers.iter().map(|server| server.said.clone()).collect(),
        relays,
        fill,
        within,
    })
}

/// The name of each VLAN these networks are in, and of every other one of
/// their site: what the router calls it, what somebody wrote down, or what the
/// switches call it.
fn names_of_vlans(
    app: &App,
    scope: &str,
    site: Option<&str>,
    here: &[&crate::model::ConfiguredNetwork],
) -> AppResult<BTreeMap<u16, String>> {
    let mut names: BTreeMap<u16, String> = BTreeMap::new();
    for row in vlans::rows(app, None, None)? {
        let of = row.vlan.site.as_deref();
        if row.vlan.name.is_empty() || prefixes::scope_of_site(of) != scope {
            continue;
        }
        // Another site may call the same number something else.
        if of == site || of.is_none() || site.is_none() {
            let better = row.documented || of == site;
            if better || !names.contains_key(&row.vlan.vid) {
                names.insert(row.vlan.vid, row.vlan.name);
            }
        }
    }
    for found in here {
        if let (Some(vid), Some(name)) = (found.vlan, &found.vlan_name) {
            names.insert(vid, name.clone());
        }
    }
    Ok(names)
}

/// The interfaces in a block that send DHCP questions on.
fn relays_of(book: &Book, entry: &Entry) -> Vec<Relay> {
    let mut relays = Vec::new();
    for (net, _, found) in &book.networks {
        if *net != entry.net {
            continue;
        }
        for to in &found.relays {
            relays.push(Relay {
                device_id: found.device_id.clone(),
                device: found.device.clone(),
                interface: found.interface.clone(),
                to: to.clone(),
                to_device: owner_of(book, to).map(|(_, device)| device.to_string()),
                read_at: found.read_at,
            });
        }
    }
    relays
}

/// The device that has an address on an interface, by id and name.
fn owner_of<'b>(book: &'b Book, ip: &str) -> Option<(&'b str, &'b str)> {
    let configured = book
        .networks
        .iter()
        .filter(|(_, address, found)| address.text == ip && !found.shut)
        .map(|(_, _, found)| (found.device_id.as_str(), found.device.as_str()));
    let seen = book
        .interfaces
        .iter()
        .filter(|(address, _)| address.text == ip)
        .map(|(_, sighting)| (sighting.device_id.as_str(), sighting.device.as_str()));
    configured.chain(seen).next()
}

// ----------------------------------------------------------------- full ranges

/// The DHCP range of one block, as an alert needs it.
#[derive(Clone, Debug)]
pub struct Range {
    /// The key its alert is raised under. Part of the contract: see
    /// [`full_key`].
    pub key: String,
    pub scope: String,
    pub cidr: String,
    pub name: String,
    /// Somebody who hands it out, or whose table shows it.
    pub device_id: Option<String>,
    pub fill: Fill,
}

/// The key an alert about a range that is running out is raised under. Whoever
/// learns of it in another way (a server's own log line) raises under this key
/// too, and one trouble stays one alert.
pub fn full_key(scope: &str, cidr: &str) -> String {
    if scope.is_empty() {
        format!("ipam:dhcp_full:{cidr}")
    } else {
        format!("ipam:dhcp_full:{scope}:{cidr}")
    }
}

/// Every range there is, each once: that of a network nobody made a block of
/// under the network's own address.
pub fn ranges(app: &App, settings: &Settings, entries: &[Entry]) -> AppResult<Vec<Range>> {
    let store = app.store();
    let mut books: BTreeMap<&str, Book> = BTreeMap::new();
    let mut ranges = Vec::new();
    for entry in entries {
        if !books.contains_key(entry.scope.as_str()) {
            books.insert(&entry.scope, Book::load(app, &entry.scope, entries)?);
        }
        let book = &books[entry.scope.as_str()];
        let mut blocks = book.within(entry);
        for inner in &mut blocks {
            if !entry.prefix.name.is_empty() {
                inner.prefix.name = format!("in {}", entry.prefix.name);
            }
        }
        if book.answers_for(entry) {
            blocks.push(entry.clone());
        }
        for block in blocks {
            let Some(fill) = book.fill(store, settings, &block)? else {
                continue;
            };
            let servers = book.servers_of(&block);
            let device_id = servers
                .first()
                .map(|server| server.said.device_id.clone())
                .or_else(|| {
                    let readers = book.readers(&block, &servers);
                    readers.keys().next().map(|id| (*id).to_string())
                });
            ranges.push(Range {
                key: full_key(&block.scope, &block.prefix.cidr),
                scope: block.scope,
                cidr: block.prefix.cidr,
                name: block.prefix.name,
                device_id,
                fill,
            });
        }
    }
    Ok(ranges)
}

// -------------------------------------------------------------- contradictions

/// What is configured and cannot be meant that way.
pub fn contradictions(app: &App, entries: &[Entry]) -> AppResult<Vec<Conflict>> {
    let mut scopes: BTreeSet<String> = entries.iter().map(|entry| entry.scope.clone()).collect();
    scopes.extend(taken::scopes(app.store())?);
    let mut found = Vec::new();
    for scope in scopes {
        let book = Book::load(app, &scope, entries)?;
        if book.servers.is_empty() && book.networks.iter().all(|(_, _, of)| of.relays.is_empty()) {
            continue;
        }
        gives_the_gateway(&book, entries, &mut found);
        overlapping(app, &book, entries, &mut found)?;
        nowhere(app, &book, entries, &mut found)?;
    }
    let mut told = BTreeSet::new();
    found.retain(|conflict| told.insert(conflict.id.clone()));
    Ok(found)
}

/// A pool that hands out the address its clients are told to send everything
/// to: whoever gets it takes the others off the network.
fn gives_the_gateway(book: &Book, entries: &[Entry], found: &mut Vec<Conflict>) {
    for server in &book.servers {
        let Some(runs) = server.runs.as_ref().filter(|_| server.said.vrf.is_none()) else {
            continue;
        };
        let home = prefixes::containing_net(entries, &book.scope, &server.net);
        // Who says it is the gateway, in the order of how near it is to the
        // server itself.
        let mut gateways: Vec<(Addr, String, Involved)> = Vec::new();
        for ip in &server.said.gateways {
            if let Ok(address) = net::addr(ip) {
                let side = Involved {
                    ip: Some(ip.clone()),
                    ..server.involved()
                };
                gateways.push((address, "the gateway it tells its clients".into(), side));
            }
        }
        for (address, taken) in &book.shared {
            if server.net.contains_addr(address) {
                let side = Involved {
                    kind: "configuration".to_string(),
                    device_id: taken.device_id.clone(),
                    device: taken.device.clone(),
                    interface: taken.interface.clone(),
                    ip: Some(address.text.clone()),
                    collected_at: taken.read_at,
                    ..Involved::default()
                };
                gateways.push((address.clone(), taken.says.clone(), side));
            }
        }
        if let Some(entry) = home
            && let Some(address) = entry
                .prefix
                .gateway
                .as_deref()
                .and_then(|ip| net::addr(ip).ok())
        {
            let side = Involved {
                prefix_id: Some(entry.prefix.id.clone()),
                cidr: Some(entry.prefix.cidr.clone()),
                ip: Some(address.text.clone()),
                ..Involved::record()
            };
            gateways.push((
                address,
                "the gateway this block is planned with".into(),
                side,
            ));
        }
        let mut told = BTreeSet::new();
        for (address, what, side) in gateways {
            let handed = runs
                .iter()
                .any(|(from, to)| *from <= address.value && address.value <= *to);
            if !handed || !server.net.contains_addr(&address) || !told.insert(address.value) {
                continue;
            }
            let mut involved = vec![server.involved()];
            if side.device_id.as_deref() != Some(server.said.device_id.as_str())
                || side.pool != server.said.pool
            {
                involved.push(side);
            } else {
                involved[0].ip = Some(address.text.clone());
            }
            found.push(Conflict {
                prefix_id: home.map(|entry| entry.prefix.id.clone()),
                detail: format!(
                    "{} hands out {}, which is {what}. The client that gets it takes the gateway \
                     away from everybody else: leave it out of the pool",
                    capital(&server.called()),
                    address.text
                ),
                involved,
                ..conflicts::plain(
                    format!(
                        "ipam:dhcp_gives_gateway:{}:{}:{}",
                        server.said.device_id, server.said.cidr, address.text
                    ),
                    ConflictKind::DhcpGivesGateway,
                    &book.scope,
                    &address.text,
                )
            });
        }
    }
}

/// Two servers that hand out the same addresses to different clients.
fn overlapping(
    app: &App,
    book: &Book,
    entries: &[Entry],
    found: &mut Vec<Conflict>,
) -> AppResult<()> {
    let known: Vec<(&Server, &Vec<Run>)> = book
        .servers
        .iter()
        .filter(|server| server.said.vrf.is_none())
        .filter_map(|server| Some((server, server.runs.as_ref()?)))
        .collect();
    let mut pairs: Vec<(&Server, &Server, Vec<Run>)> = Vec::new();
    for (index, (one, one_runs)) in known.iter().enumerate() {
        for (other, other_runs) in known.iter().skip(index + 1) {
            if other.net.family != one.net.family || other.net.base > one.net.last() {
                // They are in address order.
                break;
            }
            if one.said.device_id == other.said.device_id {
                continue;
            }
            let both = taken::joined(
                one_runs
                    .iter()
                    .flat_map(|(from, to)| {
                        other_runs
                            .iter()
                            .map(|(a, b)| ((*from).max(*a), (*to).min(*b)))
                            .filter(|(from, to)| from <= to)
                    })
                    .collect(),
            );
            if !both.is_empty() {
                pairs.push((one, other, both));
            }
        }
    }
    if pairs.is_empty() {
        return Ok(());
    }
    let ids: BTreeSet<&String> = pairs
        .iter()
        .flat_map(|(one, other, _)| [&one.said.device_id, &other.said.device_id])
        .collect();
    let same = conflicts::same_devices(app, ids)?;
    for (one, other, both) in pairs {
        if same.one(&one.said.device_id) == same.one(&other.said.device_id)
            || apart(book, one, other)
        {
            continue;
        }
        let family = one.net.family;
        let text = ranges_of(family, &both)
            .iter()
            .map(|range| {
                if range.start == range.end {
                    range.start.clone()
                } else {
                    format!("{} to {}", range.start, range.end)
                }
            })
            .collect::<Vec<_>>();
        let text = listed(&text.iter().map(String::as_str).collect::<Vec<_>>());
        // The one who was there first is not known, so the order is that of
        // the names.
        let (one, other) = if one.said.device <= other.said.device {
            (one, other)
        } else {
            (other, one)
        };
        found.push(Conflict {
            prefix_id: prefixes::containing_net(entries, &book.scope, &one.net)
                .map(|entry| entry.prefix.id.clone()),
            detail: format!(
                "{} and {} both hand out {text}. Neither knows what the other gave away, so two \
                 clients may get one address: let each leave out what the other has",
                capital(&one.called()),
                other.called()
            ),
            involved: vec![one.involved(), other.involved()],
            ..conflicts::plain(
                format!(
                    "ipam:dhcp_overlap:{}:{}:{}",
                    one.said.device_id, other.said.device_id, one.said.cidr
                ),
                ConflictKind::DhcpOverlap,
                &book.scope,
                &one.said.cidr,
            )
        });
    }
    Ok(())
}

/// Have the two routers one and the same address, and nobody says that this is
/// on purpose? Then they stand in two networks that were numbered alike, or
/// their own clash is told already. Either way what both hand out is not the
/// trouble to hear about.
fn apart(book: &Book, one: &Server, other: &Server) -> bool {
    let own = |server: &Server| -> BTreeSet<u128> {
        book.networks
            .iter()
            .filter(|(_, address, found)| {
                found.device_id == server.said.device_id && server.net.contains_addr(address)
            })
            .map(|(_, address, _)| address.value)
            .collect()
    };
    let (mine, theirs) = (own(one), own(other));
    mine.intersection(&theirs).any(|value| {
        !book
            .shared
            .iter()
            .any(|(address, _)| address.value == *value && address.family == one.net.family)
    })
}

/// A relay that asks nobody, and a pool nobody can ask.
fn nowhere(app: &App, book: &Book, entries: &[Entry], found: &mut Vec<Conflict>) -> AppResult<()> {
    let store = app.store();
    for (net, _, lan) in &book.networks {
        if lan.shut || lan.vrf.is_some() {
            continue;
        }
        for to in &lan.relays {
            let Ok(target) = net::addr(to) else { continue };
            let why = match owner_of(book, to) {
                Some((device_id, device)) => {
                    if !taken::pools_are_read(store, device_id)? {
                        continue;
                    }
                    let serves = book.servers.iter().any(|server| {
                        server.said.device_id == device_id && server.net.overlaps(net)
                    });
                    if serves {
                        continue;
                    }
                    format!(
                        "that is {device}, whose stored configuration hands out nothing for {}",
                        lan.cidr
                    )
                }
                None => match nobody_has(app, book, &target)? {
                    Some(whose) => {
                        format!("nobody has that address in the ARP table of {whose}")
                    }
                    None => continue,
                },
            };
            found.push(Conflict {
                prefix_id: entries
                    .iter()
                    .find(|entry| entry.scope == book.scope && entry.net == *net)
                    .or_else(|| prefixes::containing_net(entries, &book.scope, net))
                    .map(|entry| entry.prefix.id.clone()),
                detail: format!(
                    "{} ({}) sends the DHCP questions of {} on to {to}, and {why}. Clients there \
                     get no address from it",
                    lan.device, lan.interface, lan.cidr
                ),
                involved: vec![Involved {
                    kind: "configuration".to_string(),
                    device_id: Some(lan.device_id.clone()),
                    device: Some(lan.device.clone()),
                    interface: Some(lan.interface.clone()),
                    ip: Some(to.clone()),
                    cidr: Some(lan.cidr.clone()),
                    collected_at: Some(lan.read_at),
                    ..Involved::default()
                }],
                ..conflicts::plain(
                    format!(
                        "ipam:helper_nowhere:{}:{}:{to}",
                        lan.device_id, lan.interface
                    ),
                    ConflictKind::HelperNowhere,
                    &book.scope,
                    to,
                )
            });
        }
    }

    for server in &book.servers {
        let somebody = book
            .networks
            .iter()
            .any(|(net, _, _)| net.overlaps(&server.net))
            || book
                .interfaces
                .iter()
                .any(|(address, _)| server.net.contains_addr(address));
        if somebody || server.said.vrf.is_some() {
            continue;
        }
        found.push(Conflict {
            prefix_id: prefixes::containing_net(entries, &book.scope, &server.net)
                .map(|entry| entry.prefix.id.clone()),
            detail: format!(
                "{} hands out addresses of {}, and no interface that is known is in that network. \
                 It is left over, its network is mistyped, or the router in front of that network \
                 is not in the inventory",
                capital(&server.called()),
                server.said.cidr
            ),
            involved: vec![server.involved()],
            ..conflicts::plain(
                format!(
                    "ipam:pool_nowhere:{}:{}",
                    server.said.device_id, server.said.cidr
                ),
                ConflictKind::PoolNowhere,
                &book.scope,
                &server.said.cidr,
            )
        });
    }
    Ok(())
}

/// Is an address in a network whose router was asked who is in it, and nobody
/// has it? Answers with the router.
fn nobody_has(app: &App, book: &Book, target: &Addr) -> AppResult<Option<String>> {
    let store = app.store();
    let asked = book.networks.iter().find(|(net, _, lan)| {
        net.contains_addr(target)
            && net.host_bits() > 0
            && !lan.shut
            && lan.vrf.is_none()
            && book.tables.contains_key(&lan.device_id)
    });
    let Some((net, _, lan)) = asked else {
        return Ok(None);
    };
    // Asking everybody in a network at once is a way to ask.
    if !net.is_usable_host(target.value) {
        return Ok(None);
    }
    let known = db::record(store, &book.scope, &target.text)?.is_some()
        || !db::observations_of_ip(store, &book.scope, &target.text)?.is_empty()
        || !Claims::on(store, &book.scope, target)?.is_empty();
    Ok((!known).then(|| lan.device.clone()))
}

/// A sentence begins with a capital letter.
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Who hands out one address, each in words: "the DHCP pool STAFF on DS1".
pub fn handed_out_by(store: &Store, scope: &str, address: &Addr) -> AppResult<Vec<String>> {
    Ok(Servers::load(store, scope, Some(&address.alone()))?
        .of(address)
        .map(Server::called)
        .collect())
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn what_is_left_of_a_range_without_another() {
        assert_eq!(
            subtract(&[(1, 254)], &[(1, 1), (10, 20)]),
            [(2, 9), (21, 254)]
        );
        assert_eq!(
            subtract(&[(1, 9), (20, 30)], &[(5, 25)]),
            [(1, 4), (26, 30)]
        );
        assert_eq!(subtract(&[(1, 9)], &[(0, 9)]), []);
        assert_eq!(subtract(&[(5, 9)], &[]), [(5, 9)]);
        assert_eq!(
            subtract(&[(u128::MAX - 1, u128::MAX)], &[(0, u128::MAX)]),
            []
        );
    }

    #[test]
    fn a_time_is_told_in_the_unit_it_is_a_whole_number_of() {
        let told = [1_800, 3_600, 28_800, 86_400, 90_000, 691_200, 5_400, 45].map(spelled);
        assert_eq!(
            told,
            [
                "30 minutes",
                "hour",
                "8 hours",
                "24 hours",
                "25 hours",
                "8 days",
                "90 minutes",
                "45 seconds"
            ]
        );
    }

    #[test]
    fn what_most_configurations_say_is_shown_and_the_others_beside_it() {
        let from = |device: &str| ReadFrom {
            device_id: device.to_lowercase(),
            device: device.to_string(),
            place: String::new(),
            read_at: 1,
        };
        let said = vec![(10, from("A")), (20, from("B")), (20, from("C"))];
        let fact = filled(None, said.clone(), |a, b| a == b).expect("somebody said it");
        assert_eq!((fact.value, fact.from), (20, FilledFrom::Configuration));
        assert_eq!(fact.differs[0].read_from, [from("A")]);

        let typed = filled(Some(10), said, |a, b| a == b).expect("somebody typed it");
        assert_eq!((typed.value, typed.from), (10, FilledFrom::Plan));
        assert_eq!(typed.read_from, [from("A")], "and who agrees with them");
        assert_eq!(typed.differs[0].value, 20);
        assert!(filled::<u8>(None, Vec::new(), |a, b| a == b).is_none());
    }
}
