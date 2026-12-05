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
//! * **It never crawls into something it could not identify.** A candidate
//!   becomes a seed for the next level only when it is in the inventory, or
//!   when `add` was asked for *and* the profile registry recognised it.
//! * **The SNMP credentials are the ones the request named**, and nothing
//!   else is ever tried.
//! * **A lab device's tables name addresses inside its lab.** A simulated
//!   device is read through the simulator like any other, but an address it
//!   reports is not an address on the real network: nothing is ever sent to
//!   it. It is matched to the lab's own devices — whose addresses are read
//!   through the simulator when nothing has read them yet — and reported
//!   with the lab named; one that none of them holds is reported as known
//!   only from the table, never added and never crawled into.
//! * **A candidate on the real network gets the sweep's leash**: nothing is
//!   sent to an address in the never-scan list, nor to public address space
//!   unless the crawl asks for it and the settings allow it. Such a
//!   candidate is still reported, with the reason it was not probed.

use std::collections::{BTreeSet, HashSet};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use ipnet::IpNet;
use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::jobs::{self, JobCtx, JobSpec};
use nocturne_app::model::{Device, MonitorSpec, Transport, collections::DEVICES};
use nocturne_app::{App, AppError, AppResult, Router, collect, util};
use nocturne_drivers::model::Kind;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::db;
use crate::identify::{self, Context, Known};
use crate::model::{Found, Scan, ToldBy};
use crate::probe::Rate;
use crate::scan::{finish_find, summarise};
use crate::settings::DiscoverySettings;
use crate::targets;

/// ARP entries taken from one device. A distribution switch can know ten
/// thousand hosts; a crawl is about finding the network, not inventorying
/// every workstation on it.
const ARP_PER_DEVICE: usize = 256;
/// Next hops taken from one device's routing table, for the same reason.
const ROUTES_PER_DEVICE: usize = 128;
/// Candidates one crawl will probe, whatever its seeds hold.
const MAX_CANDIDATES: usize = 4_096;
const SNMP_PORT: u16 = 161;

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct CrawlRequest {
    /// Devices to start from. Empty = every device in the inventory.
    pub seed_device_ids: Vec<String>,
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
            seed_device_ids: Vec::new(),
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
    allow_public: bool,
}

impl Leash {
    /// Why nothing may be sent to `address`, or `None` when it may be probed.
    fn refuses(&self, address: IpAddr) -> Option<String> {
        if self.never_scan.iter().any(|block| block.contains(&address)) {
            return Some(format!(
                "{address} is in the never-scan list under Settings → Discovery, so nothing was sent to it"
            ));
        }
        if !targets::is_internal(address) && !self.allow_public {
            return Some(format!(
                "{address} is a public address, and this crawl did not ask to probe public space (`allow_public`), so nothing was sent to it"
            ));
        }
        None
    }
}

/// How far a crawl goes and what it may do on the way.
struct Plan {
    depth: u32,
    add: bool,
    use_arp: bool,
    use_routes: bool,
    leash: Leash,
}

pub async fn start(app: &App, request: CrawlRequest) -> AppResult<Value> {
    let settings = DiscoverySettings::load(app);
    if request.allow_public && !settings.allow_public {
        return Err(AppError::forbidden(
            "this installation does not allow probing public address space. Turn on `allow_public` under Settings → Discovery first",
        ));
    }
    let leash = Leash {
        never_scan: targets::never_scan_blocks(&settings.never_scan)?,
        allow_public: request.allow_public,
    };
    let depth = request.depth.clamp(1, settings.max_crawl_depth);
    let seeds = seed_devices(app, &request.seed_device_ids)?;
    if seeds.is_empty() {
        return Err(AppError::invalid(
            "there is nothing to crawl from: add a device to the inventory first, or name the seeds",
        ));
    }
    let credentials = Arc::new(crate::snmp::resolve_all(app, &request.credential_ids)?);
    let ports = match request.ports.trim() {
        "" => settings.ports.clone(),
        given => given.to_string(),
    };
    let ports = nocturne_netprobe::tcp::parse_ports(&ports)
        .map_err(|error| AppError::invalid(error.to_string()))?;

    let targets = seeds
        .iter()
        .map(|device| device.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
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
        identify_ssh: true,
        resolve_names: true,
        snmp: credentials,
        snmp_port: SNMP_PORT,
    };

    let scan_id = scan.id.clone();
    let seed_ids: Vec<String> = seeds.iter().map(|device| device.id.clone()).collect();
    let add = request.add;
    let plan = Plan {
        depth,
        add,
        use_arp: request.use_arp,
        use_routes: request.use_routes,
        leash,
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

    let mut scan = db::get_scan(app, &scan_id)?;
    scan.job_id = job.id.clone();
    db::put_scan(app, &scan)?;
    app.audit(
        "discovery.crawl",
        None,
        format!("Started a neighbour crawl from `{targets}`"),
        json!({"scan_id": scan_id, "depth": depth, "add": add, "allow_public": request.allow_public}),
    );
    Ok(json!({"job_id": job.id, "scan_id": scan_id}))
}

fn seed_devices(app: &App, ids: &[String]) -> AppResult<Vec<Device>> {
    let all: Vec<Device> = app.store().list(DEVICES)?;
    if ids.is_empty() {
        return Ok(all);
    }
    ids.iter()
        .map(|id| {
            all.iter()
                .find(|device| &device.id == id)
                .cloned()
                .ok_or_else(|| AppError::not_found(format!("device `{id}`")))
        })
        .collect()
}

async fn run(
    ctx: JobCtx,
    mut scan: Scan,
    context: Context,
    seeds: Vec<String>,
    plan: Plan,
) -> AppResult<Value> {
    let app = ctx.app().clone();
    let state = db::state(&app);
    let ignored = db::ignored_set(&app)?;
    let mut visited: HashSet<String> = HashSet::new();
    // Every address reported so far, with the lab it is in: one find per
    // address and world, the first time it is met (by the shortest path).
    let mut reported: HashSet<(Option<String>, String)> = HashSet::new();
    let mut probed: HashSet<String> = HashSet::new();
    // Lab devices whose addresses this crawl has already tried to read.
    let mut lab_read: HashSet<String> = HashSet::new();
    // Each level carries, with every device to read, the chain of devices
    // that led to it — which is what `path` on a find reports.
    let mut frontier: Vec<(String, Vec<String>)> =
        seeds.into_iter().map(|id| (id, Vec::new())).collect();
    let mut hosts: Vec<Found> = Vec::new();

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
        ctx.set_total((visited.len() + frontier.len()) as u64);

        let mut candidates: Vec<Candidate> = Vec::new();
        let mut next: Vec<(String, Vec<String>)> = Vec::new();
        for (device_id, path) in std::mem::take(&mut frontier) {
            ctx.check()?;
            if !visited.insert(device_id.clone()) {
                continue;
            }
            let device = match inventory::get(&app, &device_id) {
                Ok(device) => device,
                Err(error) => {
                    ctx.warn(error.message);
                    continue;
                }
            };
            let mut chain = path.clone();
            chain.push(device.name.clone());
            match read_tables(&ctx, &device, plan.use_arp, plan.use_routes).await {
                Ok(found) => {
                    ctx.device(
                        &device.id,
                        "info",
                        format!("`{}` knows {} address(es)", device.name, found.len()),
                    );
                    if identify::lab_of(&device).is_some() && !found.is_empty() {
                        ctx.device(
                            &device.id,
                            "info",
                            format!(
                                "`{}` is a simulated device: the addresses it knows exist only inside its lab, and nothing is sent to them on the real network",
                                device.name
                            ),
                        );
                    }
                    for mut candidate in found {
                        candidate.path = chain.clone();
                        candidates.push(candidate);
                    }
                }
                Err(error) => ctx.device(
                    &device.id,
                    "warn",
                    format!("`{}` could not be read: {}", device.name, error.message),
                ),
            }
            ctx.advance(format!("read `{}`", device.name));
        }

        // An address a lab device reports is matched to the lab's own
        // devices, so their addresses have to be known: what nothing has read
        // yet is read now, through the simulator.
        let labs: BTreeSet<String> = candidates
            .iter()
            .filter_map(|candidate| candidate.lab.clone())
            .collect();
        for lab in &labs {
            read_lab_addresses(&ctx, lab, &mut lab_read).await?;
        }

        // The inventory changes under us when `add` is on, so it is re-read
        // at every level rather than cached across the whole crawl.
        let known = Known::load(&app)?;
        for candidate in candidates {
            ctx.check()?;
            let address = candidate.address.to_string();
            if !reported.insert((candidate.lab.clone(), address.clone())) {
                continue;
            }
            if let Some(hit) = known.get(candidate.lab.as_deref(), &address).cloned() {
                // Already managed. It is still reported — "this is SW2, which
                // you already have" is worth knowing, and it is what makes a
                // crawl's coverage readable — but nothing is sent to it, and
                // it becomes a seed for the next level instead.
                let mut found = told(&candidate);
                finish_find(&app, &mut found, &known, &ignored, "", &candidate.role, &[]);
                state.push_live(&scan.id, found.clone());
                hosts.push(found);
                if !visited.contains(&hit.device_id) {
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
                report(&app, &scan.id, found, &mut hosts);
                continue;
            }
            if let Some(reason) = plan.leash.refuses(candidate.address) {
                let mut found = told(&candidate);
                found.say("address", "settings", reason);
                finish_find(&app, &mut found, &known, &ignored, "", &candidate.role, &[]);
                if plan.add {
                    ctx.info(format!(
                        "`{address}` was not probed (the never-scan list or public address space), so it was neither added nor crawled"
                    ));
                }
                report(&app, &scan.id, found, &mut hosts);
                continue;
            }
            if probed.len() >= MAX_CANDIDATES {
                ctx.warn(format!(
                    "stopping at {MAX_CANDIDATES} candidates; narrow the seeds or the depth to go further"
                ));
                break;
            }
            probed.insert(address.clone());

            let mut found = probe_candidate(&context, &candidate).await;
            finish_find(
                &app,
                &mut found,
                &known,
                &ignored,
                &seed_site(&app, &candidate),
                &candidate.role,
                &context.ports,
            );
            if plan.add && found.identified() && !found.ignored {
                match add_device(&app, &found, &candidate) {
                    Ok(device_id) => {
                        ctx.info(format!(
                            "added `{}` ({}) found through `{}`",
                            found.suggested.name, found.address, candidate.told_by.device_name
                        ));
                        found.device_id = Some(device_id.clone());
                        next.push((device_id, candidate.path.clone()));
                    }
                    Err(error) => ctx.warn(format!(
                        "`{}` could not be added: {}",
                        found.address, error.message
                    )),
                }
            } else if plan.add && !found.alive {
                ctx.info(format!(
                    "`{}` did not answer, so no device type could be matched and it was neither added nor crawled",
                    found.address
                ));
            } else if plan.add && !found.identified() {
                ctx.info(format!(
                    "`{}` answered but no device type matched it, so it was not added or crawled",
                    found.address
                ));
            }
            report(&app, &scan.id, found, &mut hosts);
        }
        frontier = next;
        let _ = db::put_hosts(&app, &scan.id, &state.live(&scan.id).unwrap_or_default());
    }

    let hosts = {
        let mut live = state.end_live(&scan.id);
        if live.is_empty() {
            live = hosts;
        }
        live.sort_by_key(|host| host.address.parse::<IpAddr>().ok());
        live
    };
    db::put_hosts(&app, &scan.id, &hosts)?;
    scan.planned = hosts.len() as u32;
    scan.probed = probed.len() as u32;
    summarise(&mut scan, &hosts);
    scan.probes_sent = context.rate.sent();
    scan.finished_at = Some(util::now_ms());
    scan.state = "finished".into();
    // In place, so that the job id written after this task started is kept
    // and a crawl deleted while it ran stays deleted.
    let summarised = &scan;
    let stored = db::update_scan(&app, &scan.id, |record| {
        record.planned = summarised.planned;
        record.probed = summarised.probed;
        record.found = summarised.found;
        record.identified = summarised.identified;
        record.new = summarised.new;
        record.probes_sent = summarised.probes_sent;
        record.finished_at = summarised.finished_at;
        record.state = summarised.state.clone();
    })?;
    if stored.is_none() {
        ctx.info("this crawl was deleted while it ran; its results were dropped");
        return Ok(Value::Null);
    }
    db::prune(&app, DiscoverySettings::load(&app).keep_scans as usize)?;

    let summary = json!({
        "scan_id": scan.id,
        "state": scan.state,
        "seeds_read": visited.len(),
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
    Ok(summary)
}

/// Announce a find, and keep it.
fn report(app: &App, scan_id: &str, found: Found, hosts: &mut Vec<Found>) {
    app.publish(
        "discovery.found",
        &json!({"scan_id": scan_id, "host": found}),
    );
    db::state(app).push_live(scan_id, found.clone());
    hosts.push(found);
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
        .filter(|device| identify::lab_of(device).as_deref() == Some(lab))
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
        if let Err(error) = ctx
            .race(collect::run(&app, &device.id, &[Kind::Interfaces]))
            .await
        {
            if error.code == "cancelled" {
                return Err(error);
            }
            ctx.device(
                &device.id,
                "warn",
                format!(
                    "`{}`: its addresses could not be read through the simulator, so nothing can be matched to it: {}",
                    device.name, error.message
                ),
            );
        }
    }
    Ok(())
}

/// Read one device's neighbour, ARP and route tables through the core.
async fn read_tables(
    ctx: &JobCtx,
    device: &Device,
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
    // A device that cannot be read at all is reported by the caller; one that
    // could be read but has no table for a kind simply contributes nothing.
    let snapshot = ctx.race(collect::run(&app, &device.id, &kinds)).await?;
    let lab = identify::lab_of(device);
    for problem in &snapshot.problems {
        ctx.device(
            &device.id,
            "warn",
            format!("`{}`: {}", device.name, problem.message),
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
        for route in snapshot.routes.clone().unwrap_or_default() {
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
                    reported_name: route.prefix.clone(),
                    ..ToldBy::default()
                },
                path: Vec::new(),
                mac: None,
                lab: lab.clone(),
            });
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
        found.say(
            "alive",
            "neighbor",
            format!(
                "did not answer any probe; `{}` has it in its {} table",
                candidate.told_by.device_name, candidate.told_by.protocol
            ),
        );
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
    let mut sentence = format!(
        "`{}` listed it in its {} table",
        told.device_name, told.protocol
    );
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

/// Add a crawled device with the seed's credential and site.
fn add_device(app: &App, found: &Found, candidate: &Candidate) -> AppResult<String> {
    let seed = inventory::get(app, &candidate.told_by.device_id)?;
    let existing: Vec<Device> = app.store().list(DEVICES)?;
    let mut name = found.suggested.name.clone();
    if existing
        .iter()
        .any(|device| device.name.eq_ignore_ascii_case(&name))
    {
        name = format!("{name} ({})", found.address);
    }
    let transport = match found.suggested.transport.as_str() {
        "ssh" => Transport::Ssh,
        "telnet" => Transport::Telnet,
        _ => Transport::None,
    };
    let device = inventory::create(
        app,
        DeviceInput {
            name: Some(name),
            address: Some(found.address.clone()),
            profile: Some(found.suggested.profile.clone()),
            transport: Some(transport),
            credential_id: seed.credential_id.clone(),
            site: Some(seed.site.clone()),
            role: Some(found.suggested.role.clone()),
            notes: Some(format!(
                "Found by a neighbour crawl: {}",
                describe(&candidate.told_by)
            )),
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
    Ok(device.device.id)
}

fn parse_address(text: &str) -> Option<IpAddr> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let address: IpAddr = text.split('/').next()?.parse().ok()?;
    // The same refusals a sweep makes: never probe multicast, broadcast or
    // the unspecified address, whatever a device's table says.
    if crate::targets::unprobeable(address).is_some() || address.is_loopback() {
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
