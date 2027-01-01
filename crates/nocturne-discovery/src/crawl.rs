//! Discovery from what is already known.
//!
//! The politest way to map a network is to ask it. Every managed device
//! already holds a list of its neighbours (CDP/LLDP), the hosts it has
//! spoken to (ARP) and the next hops it routes through; walking those tables
//! finds the network the way its own control plane sees it, without sending
//! a single packet to a stranger.
//!
//! Rules this follows, and the reasons:
//!
//! * **Every find says who told us.** `told_by` names the device, the table
//!   and the interface, and `path` is the chain of devices from the seed, so
//!   a wrong find can be traced to the table it came out of.
//! * **It only reads from devices the user already manages.** Reading a
//!   neighbour table is `collect::run`, which goes through the core's
//!   read-only command gate with the device's own credential. A candidate
//!   that is not in the inventory is probed exactly like a scan host —
//!   never logged into.
//! * **A device it reads is not new at another of its addresses.** What its
//!   interfaces hold is read with its tables when nothing has read it yet.
//! * **It never crawls into something it could not identify.** A candidate
//!   becomes a seed for the next level only when it is in the inventory, or
//!   when `add` was asked for *and* the profile registry recognised it. What
//!   a level identified is added once all of it has answered, because only
//!   then does it show which of them would get one name.
//! * **The SNMP credentials are the ones the request named**, and nothing
//!   else is ever tried.
//! * **A lab device's tables name addresses inside its lab.** A simulated
//!   device is read through the simulator like any other (or over real SSH,
//!   when its console is served with `labs.expose`), but an address it
//!   reports is not an address on the real network: nothing is ever sent to
//!   it. It is matched to the lab's own devices — whose addresses are read
//!   through the simulator when nothing has read them yet — and reported
//!   with the lab named; one that none of them holds is reported as known
//!   only from the table, never added and never crawled into.
//! * **A candidate on the real network gets the sweep's leash**: nothing is
//!   sent to an address in the never-scan list, nor to public address space
//!   unless the crawl asks for it and the settings allow it. Such a
//!   candidate is still reported, with the reason it was not probed. And a
//!   crawl probes no more addresses than a sweep may cover (`max_hosts`):
//!   what is over that is left out and counted.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use ipnet::IpNet;
use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::jobs::{self, JobCtx, JobSpec};
use nocturne_app::model::{Device, MonitorSpec, Transport, collections::DEVICES};
use nocturne_app::{App, AppError, AppResult, Router, collect, util};
use nocturne_drivers::model::Kind;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::add::Names;
use crate::db;
use crate::identify::{self, Consoles, Context, Known};
use crate::model::{Found, Scan, ToldBy};
use crate::probe::{NoEcho, Rate};
use crate::scan::{FLUSH_EVERY, FOUND_EVENTS, SNMP_PORT, finish_find, tell_no_echo};
use crate::settings::{self, DiscoverySettings};
use crate::targets;

/// ARP entries taken from one device. A distribution switch can know ten
/// thousand hosts; a crawl is about finding the network, not inventorying
/// every workstation on it.
const ARP_PER_DEVICE: usize = 256;
/// Next hops taken from one device's routing table, for the same reason.
const ROUTES_PER_DEVICE: usize = 128;
/// Seeds a crawl's record names. One can start from every device there is, and
/// the list of scans is no place for five thousand names.
const SEEDS_NAMED: usize = 20;

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct CrawlRequest {
    /// Devices to start from. Absent (or `null`) = every device in the
    /// inventory. An empty list names none and is refused: a selection
    /// filtered down to nothing must not become "everything".
    pub seed_device_ids: Option<Vec<String>>,
    /// How many levels out from the seeds.
    pub depth: u32,
    /// SNMP credentials to try on candidates, in order. Nothing else is tried.
    pub credential_ids: Vec<String>,
    /// Add what is positively identified, with the seed's credential and site.
    pub add: bool,
    /// Also walk ARP caches (hosts the seed has spoken to).
    pub use_arp: bool,
    /// Also walk routing tables (next hops).
    pub use_routes: bool,
    /// TCP ports to try on candidates; empty = the setting's ports.
    pub ports: String,
    /// Probe candidates outside private, link-local, unique-local and
    /// loopback space. Refused unless the settings allow public scans, and
    /// written into the job log when used.
    pub allow_public: bool,
    pub note: String,
}

impl Default for CrawlRequest {
    fn default() -> Self {
        CrawlRequest {
            seed_device_ids: None,
            depth: 2,
            credential_ids: Vec::new(),
            add: false,
            use_arp: true,
            use_routes: false,
            ports: String::new(),
            allow_public: false,
            note: String::new(),
        }
    }
}

/// One address a seed told us about.
#[derive(Clone, Debug)]
struct Candidate {
    address: IpAddr,
    told_by: ToldBy,
    path: Vec<String>,
    /// From the neighbour's reported capabilities, where there were any.
    role: String,
    /// A MAC the seed's own table knew.
    mac: Option<String>,
    /// The lab of the device whose table named it; `None` on the real network.
    lab: Option<String>,
}

/// What a crawl may send to a candidate on the real network: a sweep's leash.
struct Leash {
    never_scan: Vec<IpNet>,
    /// Whether this crawl was asked to probe public space…
    allow_public: bool,
    /// …and whether the settings would have let it.
    public_allowed: bool,
}

impl Leash {
    /// Why nothing may be sent to `address` — what the refusal rests on (an
    /// evidence source) and a sentence — or `None` when it may be probed.
    fn refuses(&self, address: IpAddr) -> Option<(&'static str, String)> {
        if self.never_scan.iter().any(|block| block.contains(&address)) {
            return Some((
                "settings",
                format!(
                    "{address} is in the never-scan list under Settings → Discovery, so nothing was sent to it"
                ),
            ));
        }
        if targets::is_internal(address) || self.allow_public {
            return None;
        }
        Some(if self.public_allowed {
            (
                "user",
                format!(
                    "{address} is a public address, and this crawl was not asked to probe public address space (`allow_public`), so nothing was sent to it"
                ),
            )
        } else {
            (
                "settings",
                format!(
                    "{address} is a public address, and Settings → Discovery does not allow probing public address space, so nothing was sent to it"
                ),
            )
        })
    }
}

/// How far a crawl goes and what it may do on the way.
struct Plan {
    depth: u32,
    /// The most candidates it may probe.
    max_probed: u64,
    /// Candidates probed at the same time.
    concurrency: usize,
    add: bool,
    use_arp: bool,
    use_routes: bool,
    leash: Leash,
    /// The lab devices among the inventory's that do not say they are.
    consoles: Consoles,
}

pub async fn start(app: &App, request: CrawlRequest) -> AppResult<Value> {
    let settings = DiscoverySettings::load(app)?;
    if request.allow_public && !settings.allow_public {
        return Err(AppError::forbidden(
            "this installation does not allow probing public address space. Turn on `allow_public` under Settings → Discovery first",
        ));
    }
    let leash = Leash {
        never_scan: targets::never_scan_blocks(&settings.never_scan)?,
        allow_public: request.allow_public,
        public_allowed: settings.allow_public,
    };
    let depth = request.depth.clamp(1, settings.max_crawl_depth);
    let seeds = seed_devices(app, request.seed_device_ids.as_deref())?;
    if seeds.is_empty() {
        return Err(AppError::invalid(
            "there is nothing to crawl from: add a device to the inventory first, or name the seeds",
        ));
    }
    let consoles = Consoles::served(app).await?;
    let credentials = Arc::new(crate::snmp::resolve_all(app, &request.credential_ids)?);
    let ports = settings::ports(match request.ports.trim() {
        "" => &settings.ports,
        given => given,
    })?;

    let targets = name_seeds(&seeds);
    let scan = Scan {
        id: util::new_id(),
        kind: "crawl".into(),
        targets: targets.clone(),
        note: request.note.clone(),
        started_at: util::now_ms(),
        state: "running".into(),
        ..Scan::default()
    };
    db::state(app).start_live(&scan.id);
    db::put_scan(app, &scan)?;

    let context = Context {
        probes: db::state(app).probes.get(),
        rate: Arc::new(Rate::new(settings.rate)),
        timeout: Duration::from_millis(settings.timeout_ms),
        ports,
        icmp: true,
        no_echo: NoEcho::default(),
        identify_ssh: true,
        resolve_names: true,
        lookups: Semaphore::new(identify::LOOKUPS),
        snmp: credentials,
        snmp_port: SNMP_PORT,
    };

    let scan_id = scan.id.clone();
    let seed_ids: Vec<String> = seeds.iter().map(|device| device.id.clone()).collect();
    let add = request.add;
    let plan = Plan {
        depth,
        max_probed: u64::from(settings.max_hosts),
        concurrency: settings.concurrency as usize,
        add,
        use_arp: request.use_arp,
        use_routes: request.use_routes,
        leash,
        consoles,
    };
    let job = jobs::start(
        app,
        JobSpec::new(
            "discovery.crawl",
            format!("Crawling from {} device(s)", seeds.len()),
        )
        .devices(&seed_ids),
        move |ctx| async move {
            let scan_id = scan.id.clone();
            let outcome = run(ctx.clone(), scan, context, seed_ids, plan).await;
            if let Err(error) = &outcome
                && error.code != "cancelled"
            {
                db::fail_scan(ctx.app(), &scan_id, &error.message);
            }
            outcome
        },
    );

    db::update_scan(app, &scan_id, |scan| scan.job_id = job.id.clone())?;
    app.audit(
        "discovery.crawl",
        None,
        format!(
            "Started a neighbour crawl from `{}`",
            identify::clip(&targets)
        ),
        json!({
            "scan_id": scan_id,
            "seed_device_ids": request.seed_device_ids,
            "seeds": seeds.len(),
            "depth": depth,
            "add": add,
            "allow_public": request.allow_public,
        }),
    );
    app.publish("discovery.scans_changed", &json!({"started": scan_id}));
    Ok(json!({"job_id": job.id, "scan_id": scan_id}))
}

/// The seeds as the crawl's record names them: all of them, or the first few
/// and how many more there are.
fn name_seeds(seeds: &[Device]) -> String {
    let named = seeds
        .iter()
        .take(SEEDS_NAMED)
        .map(|device| device.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    match seeds.len().saturating_sub(SEEDS_NAMED) {
        0 => named,
        more => format!("{named} and {more} more"),
    }
}

/// The devices a crawl starts from: the ones named, or the whole inventory
/// when the request names none at all.
fn seed_devices(app: &App, ids: Option<&[String]>) -> AppResult<Vec<Device>> {
    let all: Vec<Device> = app.store().list(DEVICES)?;
    let Some(ids) = ids else {
        return Ok(all);
    };
    if ids.is_empty() {
        return Err(AppError::invalid(
            "no devices were named, so there is nothing to crawl from: list `seed_device_ids`, or leave it out to start from every device in the inventory",
        ));
    }
    let mut named: HashSet<&String> = HashSet::new();
    ids.iter()
        .filter(|id| named.insert(id))
        .map(|id| {
            all.iter()
                .find(|device| &device.id == id)
                .cloned()
                .ok_or_else(|| AppError::not_found(format!("device `{id}`")))
        })
        .collect()
}

/// What a crawl has come to so far. It outlives the walk, so that a crawl
/// stopped half way through still has what it had found, like a sweep.
struct Crawl {
    scan_id: String,
    /// Devices met on the way, whether or not they could be read.
    visited: HashSet<String>,
    /// How many of them were read, and how many could not be.
    read: u32,
    failed: u32,
    /// Every address met so far, with the lab it is in: one find per address
    /// and world, the first time it is met (by the shortest path).
    met: HashSet<(Option<String>, String)>,
    /// Lab devices whose addresses this crawl has already tried to read.
    lab_read: HashSet<String>,
    /// Finds kept.
    found: u64,
    /// Candidates something was sent to, and whether one was a public address.
    probed: u64,
    public: bool,
    /// Candidates left out because the crawl had probed as many as it may.
    left_out: u64,
    /// When what it has so far was last written down.
    flushed: tokio::time::Instant,
}

impl Crawl {
    fn new(scan_id: &str) -> Crawl {
        Crawl {
            scan_id: scan_id.to_string(),
            visited: HashSet::new(),
            read: 0,
            failed: 0,
            met: HashSet::new(),
            lab_read: HashSet::new(),
            found: 0,
            probed: 0,
            public: false,
            left_out: 0,
            flushed: tokio::time::Instant::now(),
        }
    }

    /// Keep a find, and announce it one by one up to the cap a sweep has too:
    /// finds nothing is sent to come as fast as a table is read, and a crawl
    /// through a lab would otherwise flood a bus every window shares.
    fn report(&mut self, ctx: &JobCtx, context: &Context, found: Found) {
        let app = ctx.app();
        db::state(app).push_live(&self.scan_id, found.clone());
        self.found += 1;
        if self.found <= FOUND_EVENTS {
            app.publish(
                "discovery.found",
                &json!({"scan_id": self.scan_id, "host": found}),
            );
        } else if self.found == FOUND_EVENTS + 1 {
            ctx.info(format!(
                "more than {FOUND_EVENTS} addresses reported; the rest are in the crawl's results rather than in events"
            ));
        }
        if self.flushed.elapsed() >= FLUSH_EVERY {
            self.flush(app, context);
        }
    }

    /// Write what the crawl has so far, and tell the screen to read it once
    /// the finds have stopped streaming.
    fn flush(&mut self, app: &App, context: &Context) {
        self.flushed = tokio::time::Instant::now();
        let hosts = db::state(app).live(&self.scan_id).unwrap_or_default();
        let _ = db::put_hosts(app, &self.scan_id, &hosts);
        let _ = db::update_scan(app, &self.scan_id, |record| {
            self.count(record, context, &hosts);
        });
        if self.found > FOUND_EVENTS {
            app.publish(
                "discovery.progress",
                &json!({
                    "scan_id": self.scan_id,
                    "probed": self.probed,
                    "found": self.found,
                    "streaming": false,
                }),
            );
        }
    }

    /// The crawl's counters, on its record.
    fn count(&self, record: &mut Scan, context: &Context, hosts: &[Found]) {
        record.planned = self.met.len() as u32;
        record.probed = self.probed as u32;
        record.probes_sent = context.rate.sent();
        record.no_echo = context.no_echo.reasons();
        record.allow_public = self.public;
        record.devices_read = Some(self.read);
        record.devices_failed = Some(self.failed);
        record.count(hosts);
    }
}

async fn run(
    ctx: JobCtx,
    scan: Scan,
    context: Context,
    seeds: Vec<String>,
    plan: Plan,
) -> AppResult<Value> {
    let app = ctx.app().clone();
    let mut crawl = Crawl::new(&scan.id);
    // Stopped by the user, a crawl closes its record like one that ended: what
    // it found is kept, and the record says it was stopped. Any other error is
    // the job's, and `start` records it.
    let cancelled = match walk(&ctx, &context, seeds, &plan, &mut crawl).await {
        Ok(()) => false,
        Err(error) if error.code == "cancelled" => true,
        Err(error) => return Err(error),
    };

    let state = db::state(&app);
    let mut hosts = state.live(&scan.id).unwrap_or_default();
    hosts.sort_by_key(|host| host.address.parse::<IpAddr>().ok());
    db::put_hosts(&app, &scan.id, &hosts)?;
    state.end_live(&scan.id);
    // In place, so that the job id written after this task started is kept
    // and a crawl deleted while it ran stays deleted.
    let stored = db::update_scan(&app, &scan.id, |record| {
        crawl.count(record, &context, &hosts);
        record.finished_at = Some(util::now_ms());
        record.state = if cancelled { "cancelled" } else { "finished" }.into();
    })?;
    let Some(scan) = stored else {
        ctx.info("this crawl was deleted while it ran; its results were dropped");
        return if cancelled {
            Err(jobs::cancelled())
        } else {
            Ok(Value::Null)
        };
    };
    db::prune(&app)?;

    let summary = json!({
        "scan_id": scan.id,
        "state": scan.state,
        "seeds_read": crawl.read,
        "probed": scan.probed,
        "found": scan.found,
        "identified": scan.identified,
        "new": scan.new,
        "probes_sent": scan.probes_sent,
    });
    app.publish(
        "discovery.finished",
        &json!({"scan_id": scan.id, "summary": summary}),
    );
    ctx.info(format!(
        "{} device(s) read, {} could not be; {} address(es) reported, {} probed: {} identified, {} new (not in the inventory, not ignored, not inside a lab)",
        crawl.read, crawl.failed, scan.found, scan.probed, scan.identified, scan.new
    ));
    if cancelled {
        return Err(jobs::cancelled());
    }
    Ok(summary)
}

/// Read the seeds' tables, look at every address in them, and go on through
/// the devices that led to, level by level.
async fn walk(
    ctx: &JobCtx,
    context: &Context,
    seeds: Vec<String>,
    plan: &Plan,
    crawl: &mut Crawl,
) -> AppResult<()> {
    let app = ctx.app().clone();
    let ignored = db::ignored_set(&app)?;
    // Each level carries, with every device to read, the chain of devices
    // that led to it — which is what `path` on a find reports.
    let mut frontier: Vec<(String, Vec<String>)> =
        seeds.into_iter().map(|id| (id, Vec::new())).collect();

    ctx.info(format!(
        "crawling {} level(s) from {} seed(s){}",
        plan.depth,
        frontier.len(),
        if plan.add {
            ", adding what is identified"
        } else {
            ", proposing only"
        }
    ));
    if plan.leash.allow_public {
        ctx.warn("this crawl may probe public addresses, as `allow_public` asked");
    }

    for level in 1..=plan.depth {
        if frontier.is_empty() {
            break;
        }
        ctx.check()?;
        ctx.status(format!(
            "level {level}: reading {} device(s)",
            frontier.len()
        ));
        ctx.set_total((crawl.visited.len() + frontier.len()) as u64);

        let mut candidates: Vec<Candidate> = Vec::new();
        let mut next: Vec<(String, Vec<String>)> = Vec::new();
        for (device_id, path) in std::mem::take(&mut frontier) {
            ctx.check()?;
            if !crawl.visited.insert(device_id.clone()) {
                continue;
            }
            let device = match inventory::get(&app, &device_id) {
                Ok(device) => device,
                Err(error) => {
                    crawl.failed += 1;
                    ctx.warn(error.message);
                    continue;
                }
            };
            let mut chain = path.clone();
            chain.push(device.name.clone());
            let lab = plan.consoles.behind(&*context.probes, &device).await;
            let outcome = match read_tables(ctx, &device, lab, plan.use_arp, plan.use_routes).await
            {
                Ok(found) => {
                    crawl.read += 1;
                    ctx.device(
                        &device.id,
                        "info",
                        format!("`{}` knows {} address(es)", device.name, found.len()),
                    );
                    for mut candidate in found {
                        candidate.path = chain.clone();
                        candidates.push(candidate);
                    }
                    "read"
                }
                // Stopped in the middle of the read: that says nothing about
                // the device.
                Err(error) if error.code == "cancelled" => return Err(error),
                Err(error) => {
                    crawl.failed += 1;
                    ctx.device(
                        &device.id,
                        "warn",
                        format!("`{}` could not be read: {}", device.name, error.message),
                    );
                    "could not read"
                }
            };
            ctx.advance(format!("{outcome} `{}`", device.name));
        }

        // An address a lab device reports is matched to the lab's own
        // devices, so their addresses have to be known: what nothing has read
        // yet is read now, through the simulator.
        let labs: BTreeSet<String> = candidates
            .iter()
            .filter_map(|candidate| candidate.lab.clone())
            .collect();
        if !labs.is_empty() && crawl.lab_read.is_empty() {
            ctx.info(
                "what a simulated device knows exists only inside its lab: nothing is sent to those addresses on the real network, and each is matched to the lab's own devices",
            );
        }
        for lab in &labs {
            read_lab_addresses(ctx, lab, &mut crawl.lab_read).await?;
        }

        // The inventory changes under us when `add` is on, so it is re-read
        // at every level rather than cached across the whole crawl.
        let known = Known::load(&app, &plan.consoles)?;
        let mut to_probe: Vec<Candidate> = Vec::new();
        for candidate in candidates {
            ctx.check()?;
            let address = candidate.address.to_string();
            if !crawl.met.insert((candidate.lab.clone(), address.clone())) {
                continue;
            }
            if let Some(hit) = known.get(candidate.lab.as_deref(), &address).cloned() {
                // Already managed. It is still reported — "this is SW2, which
                // you already have" is worth knowing, and it is what makes a
                // crawl's coverage readable — but nothing is sent to it, and
                // it becomes a seed for the next level instead.
                let mut found = told(&candidate);
                finish_find(&app, &mut found, &known, &ignored, "", &candidate.role, &[]);
                crawl.report(ctx, context, found);
                // Two of its addresses can turn up in the same tables; it is
                // read once.
                if !crawl.visited.contains(&hit.device_id)
                    && !next.iter().any(|(id, _)| id == &hit.device_id)
                {
                    next.push((hit.device_id, candidate.path.clone()));
                }
                continue;
            }
            if candidate.lab.is_some() {
                // Inside a lab and none of its devices: what the table says is
                // all there is to say, and nothing is sent to find out more.
                let mut found = told(&candidate);
                finish_find(&app, &mut found, &known, &ignored, "", &candidate.role, &[]);
                if plan.add {
                    ctx.info(format!(
                        "`{address}` exists only inside the lab of `{}` and none of the lab's devices holds it, so it was neither added nor crawled",
                        candidate.told_by.device_name
                    ));
                }
                crawl.report(ctx, context, found);
                continue;
            }
            if let Some((source, reason)) = plan.leash.refuses(candidate.address) {
                let mut found = told(&candidate);
                if plan.add {
                    ctx.info(format!("{reason}, and it was neither added nor crawled"));
                }
                found.say("address", source, reason);
                finish_find(&app, &mut found, &known, &ignored, "", &candidate.role, &[]);
                crawl.report(ctx, context, found);
                continue;
            }
            if crawl.probed + to_probe.len() as u64 >= plan.max_probed {
                // Only this one: a device that is managed further down the
                // tables costs no probe, and is still read.
                crawl.left_out += 1;
                continue;
            }
            to_probe.push(candidate);
        }

        // As many at a time as a sweep may have in flight: an ARP table is
        // mostly machines that answer nothing, and each of those takes every
        // probe's timeout. The answers are taken in the order of the tables,
        // whichever comes first, so that the same network gives the same paths.
        let total = to_probe.len();
        crawl.public |= to_probe
            .iter()
            .any(|candidate| !targets::is_internal(candidate.address));
        let mut answers = futures::stream::iter(to_probe)
            .map(|candidate| async move {
                let found = probe_candidate(context, &candidate).await;
                (candidate, found)
            })
            .buffered(plan.concurrency.max(1));
        let mut done = 0usize;
        let mut identified: Vec<Candidate> = Vec::new();
        while let Some((candidate, mut found)) =
            ctx.race(async { Ok(answers.next().await) }).await?
        {
            done += 1;
            ctx.status(format!(
                "level {level}: {done} of {total} address(es) probed"
            ));
            tell_no_echo(ctx, context);
            if context.asks(candidate.address) {
                crawl.probed += 1;
            }
            finish_find(
                &app,
                &mut found,
                &known,
                &ignored,
                &seed_site(&app, &candidate),
                &candidate.role,
                &context.ports,
            );
            if plan.add && found.ignored {
                ctx.info(format!(
                    "`{}` is on the ignore list, so it was neither added nor crawled",
                    found.address
                ));
            } else if plan.add && found.identified() {
                identified.push(candidate);
            } else if plan.add && !context.asks(candidate.address) {
                ctx.info(format!(
                    "nothing could be sent to `{}`, so no device type could be matched and it was neither added nor crawled",
                    found.address
                ));
            } else if plan.add && !found.alive {
                ctx.info(format!(
                    "`{}` did not answer, so no device type could be matched and it was neither added nor crawled",
                    found.address
                ));
            } else if plan.add {
                ctx.info(format!(
                    "`{}` answered but no device type matched it, so it was not added or crawled",
                    found.address
                ));
            }
            crawl.report(ctx, context, found);
        }
        drop(answers);
        next.extend(add_identified(ctx, &crawl.scan_id, &identified)?);
        frontier = next;
        crawl.flush(&app, context);
    }
    if crawl.left_out > 0 {
        ctx.warn(format!(
            "{} more address(es) were named than this crawl may probe, so nothing was sent to them and they are not in the list: a crawl probes at most {} (`max_hosts` under Settings → Discovery). Start from fewer devices, or go fewer levels out",
            crawl.left_out, plan.max_probed
        ));
    }
    Ok(())
}

/// Add what one level identified, now that all of it has answered: only then
/// does it show which of them would get one name. The devices added are the
/// next to be read, each with the chain that led to it.
fn add_identified(
    ctx: &JobCtx,
    scan_id: &str,
    identified: &[Candidate],
) -> AppResult<Vec<(String, Vec<String>)>> {
    let mut added = Vec::new();
    if identified.is_empty() {
        return Ok(added);
    }
    let app = ctx.app();
    let state = db::state(app);
    let mut finds = state.live(scan_id).unwrap_or_default();
    identify::name_together(&mut finds);
    let finds: HashMap<&str, &Found> = finds
        .iter()
        .filter(|found| found.lab_id.is_none())
        .map(|found| (found.address.as_str(), found))
        .collect();
    let joining: Vec<(&Candidate, &Found)> = identified
        .iter()
        .filter_map(|candidate| {
            let found = finds.get(candidate.address.to_string().as_str())?;
            Some((candidate, *found))
        })
        .collect();
    let mut names = Names::of(app, joining.iter().map(|(_, found)| *found))?;
    for (candidate, found) in joining {
        ctx.check()?;
        let made = names
            .give(found)
            .map_err(AppError::conflict)
            .and_then(|given| add_device(app, found, candidate, given));
        let device = match made {
            Ok(device) => device,
            Err(error) => {
                ctx.warn(format!(
                    "`{}` could not be added: {}",
                    found.address, error.message
                ));
                continue;
            }
        };
        ctx.info(format!(
            "added `{}` ({}) found through `{}`",
            device.name, found.address, candidate.told_by.device_name
        ));
        state.amend_live(scan_id, |find| {
            if find.lab_id.is_none() && find.address == found.address {
                find.device_id = Some(device.id.clone());
                find.device_name = Some(device.name.clone());
            }
        });
        added.push((device.id, candidate.path.clone()));
    }
    Ok(added)
}

/// Read the interfaces of a lab's devices that nothing has read yet, through
/// the simulator, so that an address a lab device reports can be matched to
/// the lab device that holds it. Each device is tried once per crawl, and
/// nothing here leaves the simulator.
async fn read_lab_addresses(ctx: &JobCtx, lab: &str, tried: &mut HashSet<String>) -> AppResult<()> {
    let app = ctx.app().clone();
    let devices: Vec<Device> = app.store().list(DEVICES)?;
    for device in devices
        .iter()
        .filter(|device| device.network().as_deref() == Some(lab))
    {
        if !tried.insert(device.id.clone())
            || collect::latest(&app, &device.id, Kind::Interfaces)?.is_some()
        {
            continue;
        }
        ctx.check()?;
        ctx.status(format!(
            "reading the addresses of `{}` through the simulator",
            device.name
        ));
        let reason = match ctx
            .race(collect::run(&app, &device.id, &[Kind::Interfaces]))
            .await
        {
            Ok(snapshot) if snapshot.interfaces.is_some() => continue,
            Ok(snapshot) => snapshot
                .problems
                .into_iter()
                .map(|problem| problem.message)
                .collect::<Vec<_>>()
                .join("; "),
            Err(error) if error.code == "cancelled" => return Err(error),
            Err(error) => error.message,
        };
        ctx.device(
            &device.id,
            "warn",
            format!(
                "`{}`: its addresses could not be read through the simulator, so nothing can be matched to it: {reason}",
                device.name
            ),
        );
    }
    Ok(())
}

/// Read one device's neighbour, ARP and route tables through the core, and the
/// addresses of its own interfaces when they are not known yet.
///
/// `lab` is the lab the device lives in, if it does: then so do the addresses
/// it reports.
async fn read_tables(
    ctx: &JobCtx,
    device: &Device,
    lab: Option<String>,
    use_arp: bool,
    use_routes: bool,
) -> AppResult<Vec<Candidate>> {
    let app = ctx.app().clone();
    let mut kinds = vec![Kind::Neighbors];
    if use_arp {
        kinds.push(Kind::Arp);
    }
    if use_routes {
        kinds.push(Kind::Routes);
    }
    // Its own addresses too, when nothing has read them yet: an ARP table
    // lists the device's own interfaces beside the hosts, and a neighbour
    // names the one that faces it. Each would be a new find of a device that
    // is managed already, and a crawl that adds would add it again under each.
    // (A lab's devices are read all at once, in `read_lab_addresses`.)
    let own_unknown = device.network().is_none()
        && collect::latest(&app, &device.id, Kind::Interfaces)?.is_none();
    if own_unknown {
        kinds.push(Kind::Interfaces);
    }
    let snapshot = ctx.race(collect::run(&app, &device.id, &kinds)).await?;
    for problem in &snapshot.problems {
        ctx.device(
            &device.id,
            "warn",
            format!("`{}`: {}", device.name, problem.message),
        );
    }
    // A table that could not be read is unknown, not empty, and the log now
    // names it. With none of them read this device was not read, though the
    // login worked: to count it as read would say that it knows nobody.
    if snapshot.neighbors.is_none() && snapshot.arp.is_none() && snapshot.routes.is_none() {
        return Err(AppError::unavailable(
            "it gave none of the tables this crawl asked for",
        ));
    }
    if own_unknown && snapshot.interfaces.is_none() {
        ctx.device(
            &device.id,
            "warn",
            format!(
                "`{}`: the addresses of its own interfaces could not be read, so it may be listed as new at another of them",
                device.name
            ),
        );
    }

    let mut candidates = Vec::new();
    {
        for neighbor in snapshot.neighbors.clone().unwrap_or_default() {
            let Some(address) = parse_address(&neighbor.address) else {
                continue;
            };
            candidates.push(Candidate {
                address,
                role: role_from(&neighbor.capabilities),
                told_by: ToldBy {
                    device_id: device.id.clone(),
                    device_name: device.name.clone(),
                    protocol: if neighbor.protocol.is_empty() {
                        "neighbor".into()
                    } else {
                        neighbor.protocol.clone()
                    },
                    local_interface: neighbor.local_interface.clone(),
                    remote_interface: neighbor.remote_interface.clone(),
                    reported_name: neighbor.device.clone(),
                    capabilities: neighbor.capabilities.clone(),
                    ..ToldBy::default()
                },
                path: Vec::new(),
                mac: None,
                lab: lab.clone(),
            });
        }
    }
    if use_arp {
        let arp = snapshot.arp.clone().unwrap_or_default();
        if arp.len() > ARP_PER_DEVICE {
            ctx.device(
                &device.id,
                "info",
                format!(
                    "`{}` knows {} ARP entries; only the first {ARP_PER_DEVICE} are candidates",
                    device.name,
                    arp.len()
                ),
            );
        }
        for entry in arp.into_iter().take(ARP_PER_DEVICE) {
            let Some(address) = parse_address(&entry.ip) else {
                continue;
            };
            candidates.push(Candidate {
                address,
                role: String::new(),
                told_by: ToldBy {
                    device_id: device.id.clone(),
                    device_name: device.name.clone(),
                    protocol: "arp".into(),
                    local_interface: entry.interface.clone(),
                    ..ToldBy::default()
                },
                path: Vec::new(),
                mac: Some(entry.mac.clone()).filter(|mac| !mac.is_empty()),
                lab: lab.clone(),
            });
        }
    }
    if use_routes {
        let mut hops = HashSet::new();
        // One that stands by has a next hop that is there all the same; one that
        // somebody switched off names a router that may be long gone.
        let routes = snapshot.routes.clone().unwrap_or_default();
        for route in routes.into_iter().filter(|route| !route.disabled) {
            let Some(address) = parse_address(&route.next_hop) else {
                continue;
            };
            if !hops.insert(address) || hops.len() > ROUTES_PER_DEVICE {
                continue;
            }
            candidates.push(Candidate {
                address,
                role: String::new(),
                told_by: ToldBy {
                    device_id: device.id.clone(),
                    device_name: device.name.clone(),
                    protocol: "route".into(),
                    local_interface: route.interface.clone(),
                    prefix: route.prefix.clone(),
                    ..ToldBy::default()
                },
                path: Vec::new(),
                mac: None,
                lab: lab.clone(),
            });
        }
        if hops.len() > ROUTES_PER_DEVICE {
            ctx.device(
                &device.id,
                "info",
                format!(
                    "`{}` routes through {} next hops; only the first {ROUTES_PER_DEVICE} are candidates",
                    device.name,
                    hops.len()
                ),
            );
        }
    }
    Ok(candidates)
}

/// Probe a candidate on the real network the way a sweep probes an address,
/// and record who sent us.
async fn probe_candidate(context: &Context, candidate: &Candidate) -> Found {
    let mut found = identify::probe_address(context, candidate.address).await;
    if !found.alive {
        // It did not answer us. That is not the same as "it is not there":
        // a device Nocturne manages had it in a table, and the record says so.
        found.via = "neighbor".into();
        if context.asks(candidate.address) {
            found.say(
                "alive",
                "neighbor",
                format!(
                    "{}; `{}` has it in its {} table",
                    match context.no_echo.to(candidate.address) {
                        false => "did not answer any probe",
                        true => context.silence(candidate.address),
                    },
                    candidate.told_by.device_name,
                    candidate.told_by.protocol
                ),
            );
        } else {
            // No word on whether it is there: it was not asked.
            found.say(
                "address",
                "default",
                "this machine can send no echo request, and this crawl was given no other way to ask, so nothing was sent to it",
            );
        }
    }
    identify::resolve_name(context, candidate.address, &mut found).await;
    found.say("told_by", "neighbor", describe(&candidate.told_by));
    seed_mac(&mut found, candidate);
    found.told_by = Some(candidate.told_by.clone());
    found.path = candidate.path.clone();
    found
}

/// A find for a candidate nothing is sent to: what the seed's table says,
/// and nothing a probe would have said.
fn told(candidate: &Candidate) -> Found {
    let address = candidate.address.to_string();
    let mut found = Found {
        address: address.clone(),
        via: "neighbor".into(),
        found_at: util::now_ms(),
        told_by: Some(candidate.told_by.clone()),
        path: candidate.path.clone(),
        lab_id: candidate.lab.clone(),
        ..Found::default()
    };
    found.say("told_by", "neighbor", describe(&candidate.told_by));
    if candidate.lab.is_some() {
        found.say(
            "lab_id",
            "lab",
            format!(
                "`{}` is a simulated device, so {address} exists only inside its lab: nothing was sent to it on the real network",
                candidate.told_by.device_name
            ),
        );
    }
    seed_mac(&mut found, candidate);
    found
}

/// The MAC the seed's own table holds for the candidate, in its words.
fn seed_mac(found: &mut Found, candidate: &Candidate) {
    let Some(reported) = &candidate.mac else {
        return;
    };
    // Devices spell MAC addresses in their own notation (`001b.21aa.bbcc`
    // on IOS); the record keeps one spelling and the evidence keeps the
    // device's own words.
    let parsed = nocturne_tools::mac::info(reported).ok();
    let mac = parsed
        .as_ref()
        .map(|info| info.colon.clone())
        .unwrap_or_else(|| reported.clone());
    found.say(
        "mac",
        "neighbor",
        format!(
            "`{}` has {} at {reported}",
            candidate.told_by.device_name, found.address
        ),
    );
    if let Some(vendor) = parsed.as_ref().and_then(|info| info.vendor.clone()) {
        found.say(
            "vendor",
            "oui",
            format!("the OUI registry assigns {mac} to {vendor}"),
        );
        found.vendor = Some(vendor);
    }
    found.mac = Some(mac);
}

fn describe(told: &ToldBy) -> String {
    let mut sentence = if told.prefix.is_empty() {
        format!(
            "`{}` listed it in its {} table",
            told.device_name, told.protocol
        )
    } else {
        format!(
            "`{}` has it as the next hop to `{}` in its {} table",
            told.device_name, told.prefix, told.protocol
        )
    };
    if !told.reported_name.is_empty() {
        sentence.push_str(&format!(" as `{}`", told.reported_name));
    }
    if !told.local_interface.is_empty() {
        sentence.push_str(&format!(" on {}", told.local_interface));
    }
    if !told.remote_interface.is_empty() {
        sentence.push_str(&format!(" (its {})", told.remote_interface));
    }
    sentence
}

/// A role from what the neighbour said it can do — the only honest source of
/// one. Capabilities are the device's own word, spelled the way CDP and LLDP
/// spell them.
fn role_from(capabilities: &str) -> String {
    let lower = capabilities.to_lowercase();
    let has = |word: &str| {
        lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|part| part == word)
    };
    if has("router") || has("r") {
        "router".into()
    } else if has("switch") || has("bridge") || has("s") || has("b") {
        "switch".into()
    } else if has("wlan") || has("ap") || has("w") {
        "wireless".into()
    } else if has("phone") || has("p") {
        "phone".into()
    } else {
        String::new()
    }
}

fn seed_site(app: &App, candidate: &Candidate) -> String {
    inventory::get(app, &candidate.told_by.device_id)
        .map(|device| device.site)
        .unwrap_or_default()
}

/// Add a crawled device with the seed's credential and site, under the name
/// it was given and with the reason when that is not the one it was found by.
fn add_device(
    app: &App,
    found: &Found,
    candidate: &Candidate,
    (name, why): (String, Option<String>),
) -> AppResult<Device> {
    let seed = inventory::get(app, &candidate.told_by.device_id)?;
    let mut notes = format!(
        "Found by a neighbour crawl: {}",
        describe(&candidate.told_by)
    );
    if let Some(why) = why {
        notes.push_str(&format!("\nIts name: {why}"));
    }
    let transport = match found.suggested.transport.as_str() {
        "ssh" => Transport::Ssh,
        "telnet" => Transport::Telnet,
        _ => Transport::None,
    };
    let created = inventory::create(
        app,
        DeviceInput {
            name: Some(name),
            address: Some(found.address.clone()),
            profile: Some(found.suggested.profile.clone()),
            transport: Some(transport),
            credential_id: seed.credential_id.clone(),
            site: Some(seed.site.clone()),
            role: Some(found.suggested.role.clone()),
            notes: Some(notes),
            monitor: Some(MonitorSpec {
                enabled: true,
                icmp: true,
                snmp: found.snmp.is_some(),
                snmp_credential_id: found.snmp.as_ref().map(|snmp| snmp.credential_id.clone()),
                ..MonitorSpec::default()
            }),
            ..DeviceInput::default()
        },
    )?;
    Ok(created.device)
}

fn parse_address(text: &str) -> Option<IpAddr> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let address = targets::canonical(text.split('/').next()?.parse().ok()?);
    // The same refusals a sweep makes: never probe multicast, broadcast or
    // the unspecified address, whatever a device's table says.
    if targets::unprobeable(address).is_some() || address.is_loopback() {
        return None;
    }
    Some(address)
}

pub fn register(router: &mut Router) {
    router.add(
        "discovery.crawl",
        |app: App, request: CrawlRequest| async move { start(&app, request).await },
    );
}
