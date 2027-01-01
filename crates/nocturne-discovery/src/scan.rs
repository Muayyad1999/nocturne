//! Sweeping a range: the job, its events, and the record it leaves behind.
//!
//! A scan is a job, so it appears beside everything else a user has running,
//! reports progress, writes a log that says what it did and to how many
//! addresses — and can be stopped from the same button as everything else.
//! Cancelling is checked between addresses and inside every probe, so a
//! stopped scan stops sending immediately rather than draining its queue.

use std::collections::HashSet;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures::StreamExt;
use nocturne_app::jobs::{self, JobCtx, JobSpec};
use nocturne_app::{App, AppError, AppResult, Router, util};
use nocturne_netprobe::local::Neighbour;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db;
use crate::identify::{self, Consoles, Context, Known, Neighbours};
use crate::model::{Found, Scan, ScanRequest};
use crate::probe::{NoEcho, Rate};
use crate::settings::{self, DiscoverySettings};
use crate::targets;

/// How many `discovery.found` events one scan streams before it asks the UI
/// to read the results instead. A /16 of answering hosts, or a crawl through
/// a hundred ARP tables, must not push tens of thousands of payloads through
/// a bus every window shares.
pub(crate) const FOUND_EVENTS: u64 = 200;
/// How often a scan writes what it has found so far, and how often it
/// publishes progress once it has stopped streaming finds.
pub(crate) const FLUSH_EVERY: Duration = Duration::from_millis(750);
/// How many names are asked of the resolver at once for hosts that only the
/// neighbour table knows. No rate holds these back, and a resolver is one
/// machine, however many a scan may probe together.
const LOOKUPS: usize = 64;
/// The UDP port SNMP is asked on unless a scan says otherwise.
pub(crate) const SNMP_PORT: u16 = 161;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScansParams {
    pub limit: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScanGetParams {
    pub scan_id: String,
    /// Leave out finds that are already in the inventory.
    pub only_new: bool,
    /// Words that must all appear in a find: in its address, any of its names,
    /// who told us about it, its hardware, device type, ports or banners.
    pub query: Option<String>,
    /// Finds per page. A sweep of a /16 can answer tens of thousands of
    /// times, which is not a payload to hand a browser in one piece.
    pub limit: Option<u32>,
    /// Rows already received, as a decimal string. A page shorter than
    /// `limit` is the last one.
    pub cursor: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ScanDeleteParams {
    pub scan_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct ScanGet {
    pub scan: Scan,
    pub hosts: Vec<Found>,
    /// Finds matching the filters, before paging.
    pub total: usize,
}

/// Start a sweep. Everything that can be refused is refused here, before a
/// single packet is sent, so the user gets a reason and not a failed job.
pub async fn start(app: &App, request: ScanRequest) -> AppResult<Value> {
    let settings = DiscoverySettings::load(app)?;
    let limits = settings.limits(&request);

    if request.allow_public && !settings.allow_public {
        return Err(AppError::forbidden(
            "this installation does not allow sweeping public address space. Turn on `allow_public` under Settings → Discovery first",
        ));
    }
    let plan = targets::plan(
        &request.targets,
        limits.max_hosts,
        request.allow_public,
        &settings.never_scan,
    )
    .await?;

    // Left out, `ports` means the settings' list; an empty one means none.
    let ports = settings::ports(request.ports.as_deref().unwrap_or(&settings.ports))?;
    if !request.icmp && ports.is_empty() && request.snmp_credential_ids.is_empty() {
        return Err(AppError::invalid(
            "a scan with no echo requests, no ports and no SNMP credential has no way to find anything",
        ));
    }
    // Resolving now means a locked vault or a credential without a community
    // is an error on the button, not a surprise half way through a sweep.
    let credentials = Arc::new(crate::snmp::resolve_all(app, &request.snmp_credential_ids)?);

    let scan = Scan {
        id: util::new_id(),
        kind: "sweep".into(),
        targets: request.targets.trim().to_string(),
        note: request.note.clone(),
        started_at: util::now_ms(),
        state: "running".into(),
        planned: plan.addresses.len() as u32,
        allow_public: plan.public,
        ..Scan::default()
    };

    let title = format!(
        "Scanning {} ({} addresses)",
        identify::clip(&scan.targets),
        plan.addresses.len()
    );
    let context = Context {
        probes: db::state(app).probes.get(),
        rate: Arc::new(Rate::new(limits.rate)),
        timeout: Duration::from_millis(limits.timeout_ms),
        ports,
        icmp: request.icmp,
        no_echo: NoEcho::default(),
        identify_ssh: request.identify_ssh,
        resolve_names: request.resolve_names,
        snmp: credentials,
        snmp_port: match request.snmp_port {
            0 => SNMP_PORT,
            port => port,
        },
    };

    db::state(app).start_live(&scan.id);
    db::put_scan(app, &scan)?;
    let scan_id = scan.id.clone();
    let started = scan.clone();
    let notes = plan.notes.clone();
    let addresses = plan.addresses.clone();
    let concurrency = limits.concurrency as usize;
    let rate = limits.rate;

    let job = jobs::start(
        app,
        JobSpec::new("discovery.scan", title).total(addresses.len() as u64),
        move |ctx| async move {
            let scan_id = scan.id.clone();
            let outcome = run(
                ctx.clone(),
                scan,
                context,
                addresses,
                notes,
                concurrency,
                rate,
            )
            .await;
            // A scan whose job failed must not stay `running` for ever: the
            // record carries the reason, and the retention sweep can reach it.
            if let Err(error) = &outcome
                && error.code != "cancelled"
            {
                crate::db::fail_scan(ctx.app(), &scan_id, &error.message);
            }
            outcome
        },
    );

    db::update_scan(app, &scan_id, |scan| scan.job_id = job.id.clone())?;
    app.audit(
        "discovery.scan",
        None,
        format!(
            "Started a discovery scan of `{}`",
            identify::clip(&started.targets)
        ),
        json!({
            "scan_id": scan_id,
            "targets": started.targets,
            "addresses": started.planned,
            "allow_public": started.allow_public,
        }),
    );
    app.publish("discovery.scans_changed", &json!({"started": scan_id}));
    Ok(json!({"job_id": job.id, "scan_id": scan_id}))
}

/// The sweep itself.
async fn run(
    ctx: JobCtx,
    mut scan: Scan,
    context: Context,
    addresses: Vec<IpAddr>,
    notes: Vec<String>,
    concurrency: usize,
    rate: u32,
) -> AppResult<Value> {
    let app = ctx.app().clone();
    for note in &notes {
        ctx.info(note);
    }
    ctx.info(format!(
        "{} addresses, at most {rate} probes per second, {concurrency} at a time",
        addresses.len()
    ));
    if scan.allow_public {
        ctx.warn("this scan covers public address space, as `allow_public` asked");
    }
    if !context.snmp.is_empty() {
        ctx.info(format!(
            "SNMP will be asked of every address, with {} credential(s): {}",
            context.snmp.len(),
            context
                .snmp
                .iter()
                .map(|credential| credential.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let state = db::state(&app);
    let known = Known::load(&app, &consoles_or_none(&app).await)?;
    let ignored = db::ignored_set(&app)?;
    let context = Arc::new(context);
    let streamed = Arc::new(AtomicU64::new(0));
    let probed = Arc::new(AtomicU64::new(0));

    // A ticker writes what has been found and sent so far, so that a scan the
    // process does not live to finish still says how far it got, and keeps the
    // UI's counters moving; the finds themselves stream as events until the cap.
    let flusher = {
        let (app, scan_id, context, probed, streamed) = (
            app.clone(),
            scan.id.clone(),
            context.clone(),
            probed.clone(),
            streamed.clone(),
        );
        let token = ctx.token().clone();
        tokio::spawn(async move {
            let state = db::state(&app);
            loop {
                tokio::select! {
                    _ = token.cancelled() => return,
                    _ = tokio::time::sleep(FLUSH_EVERY) => {}
                }
                let Some(hosts) = state.live(&scan_id) else {
                    return;
                };
                let _ = db::put_hosts(&app, &scan_id, &hosts);
                let _ = db::update_scan(&app, &scan_id, |record| {
                    record.probed = probed.load(Ordering::Relaxed) as u32;
                    record.probes_sent = context.rate.sent();
                    record.no_echo = context.no_echo.reasons();
                    record.count(&hosts);
                });
                if streamed.load(Ordering::Relaxed) >= FOUND_EVENTS {
                    app.publish(
                        "discovery.progress",
                        &json!({
                            "scan_id": scan_id,
                            "probed": probed.load(Ordering::Relaxed),
                            "found": hosts.len(),
                            "streaming": false,
                        }),
                    );
                }
            }
        })
    };

    let results = ctx
        .for_each(addresses.clone(), concurrency.max(1), |ctx, address| {
            let (app, context, known, ignored, streamed, probed, scan_id) = (
                app.clone(),
                context.clone(),
                &known,
                &ignored,
                streamed.clone(),
                probed.clone(),
                scan.id.clone(),
            );
            async move {
                ctx.check()?;
                let mut found = identify::probe_address(&context, address).await;
                tell_no_echo(&ctx, &context);
                if context.asks(address) {
                    probed.fetch_add(1, Ordering::Relaxed);
                }
                if !found.alive {
                    return Ok(false);
                }
                identify::resolve_name(&context, address, &mut found).await;
                finish_find(&app, &mut found, known, ignored, "", "", &context.ports);
                ctx.status(format!("{} answered", found.address));
                report(&ctx, &scan_id, &streamed, found);
                Ok(true)
            }
        })
        .await;
    // What follows writes the final finds and counters. The ticker is stopped
    // first, and waited for: one last tick must not write older ones over them.
    flusher.abort();
    let _ = flusher.await;

    let mut cancelled = results
        .iter()
        .any(|result| matches!(result, Err(error) if error.code == "cancelled"));
    for error in results.iter().filter_map(|result| result.as_ref().err()) {
        if error.code != "cancelled" {
            ctx.warn(error.message.clone());
        }
    }

    // The finds stay live — readable as they come — until the final set is
    // stored: reading the neighbour table can take a while (it asks the
    // resolver), and can be stopped like the sweep itself.
    if !cancelled {
        let sweep = Sweep {
            scan_id: &scan.id,
            context: &context,
            known: &known,
            ignored: &ignored,
            streamed: &streamed,
        };
        cancelled = match read_neighbours(&ctx, &sweep, &addresses, concurrency).await {
            Ok(()) => false,
            Err(error) if error.code == "cancelled" => true,
            Err(error) => return Err(error),
        };
    }
    // Nothing was sent to anybody: that is no search that found little. What
    // the neighbour table had is kept with the failed scan.
    if !cancelled && !addresses.iter().any(|address| context.asks(*address)) {
        let reasons = context.no_echo.reasons();
        db::update_scan(&app, &scan.id, |record| {
            record.probed = 0;
            record.probes_sent = context.rate.sent();
            record.no_echo = reasons.clone();
        })?;
        return Err(AppError::unavailable(format!(
            "no echo request can be sent from this computer, and this scan was given no other way to find a host: {}",
            reasons.unwrap_or_default()
        )));
    }
    let mut hosts = state.live(&scan.id).unwrap_or_default();
    hosts.sort_by_key(|host| host.address.parse::<IpAddr>().ok());
    db::put_hosts(&app, &scan.id, &hosts)?;
    state.end_live(&scan.id);
    scan.count(&hosts);

    scan.probed = probed.load(Ordering::Relaxed) as u32;
    scan.probes_sent = context.rate.sent();
    scan.no_echo = context.no_echo.reasons();
    scan.finished_at = Some(util::now_ms());
    scan.state = if cancelled { "cancelled" } else { "finished" }.into();
    // The record is updated in place rather than overwritten, because the
    // job id was written to it after this task was handed its copy — and
    // because a scan deleted while it ran must stay deleted.
    let summarised = &scan;
    let stored = db::update_scan(&app, &scan.id, |record| {
        record.probed = summarised.probed;
        record.probes_sent = summarised.probes_sent;
        record.no_echo = summarised.no_echo.clone();
        record.finished_at = summarised.finished_at;
        record.state = summarised.state.clone();
        record.found = summarised.found;
        record.identified = summarised.identified;
        record.new = summarised.new;
    })?;
    if stored.is_none() {
        ctx.info("this scan was deleted while it ran; its results were dropped");
        return if cancelled {
            Err(jobs::cancelled())
        } else {
            Ok(Value::Null)
        };
    }
    db::prune(&app)?;

    let summary = json!({
        "scan_id": scan.id,
        "state": scan.state,
        "probed": scan.probed,
        "planned": scan.planned,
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
        "{} of {} addresses answered: {} identified, {} new (neither in the inventory nor ignored)",
        scan.found, scan.probed, scan.identified, scan.new
    ));
    if cancelled {
        return Err(jobs::cancelled());
    }
    Ok(summary)
}

/// Say once in the job log why no echo request can be sent, as soon as that is
/// known: the scan goes on with what else it may send.
pub(crate) fn tell_no_echo(ctx: &JobCtx, context: &Context) {
    while let Some(reason) = context.no_echo.untold() {
        ctx.warn(format!(
            "echo requests could not be sent, so a host that answers nothing else is not found: {reason}"
        ));
    }
}

/// What the steps of a sweep share.
struct Sweep<'a> {
    scan_id: &'a str,
    context: &'a Context,
    known: &'a Known,
    ignored: &'a HashSet<String>,
    /// Finds announced so far.
    streamed: &'a AtomicU64,
}

/// Keep a find where it can be read, and announce it: one by one up to the
/// cap, and after that not at all, because by then a screen reads them.
fn report(ctx: &JobCtx, scan_id: &str, streamed: &AtomicU64, found: Found) {
    let app = ctx.app();
    db::state(app).push_live(scan_id, found.clone());
    let already = streamed.fetch_add(1, Ordering::Relaxed);
    if already < FOUND_EVENTS {
        app.publish(
            "discovery.found",
            &json!({"scan_id": scan_id, "host": found}),
        );
    } else if already == FOUND_EVENTS {
        ctx.info(format!(
            "more than {FOUND_EVENTS} hosts have answered; the rest are in the scan's results rather than in events"
        ));
    }
}

/// What this machine's neighbour table adds once every address was probed: the
/// hardware address of each host on a segment this machine is attached to, and
/// the hosts that ignored every probe but could not ignore an ARP request.
/// What answers for several addresses is no evidence of a host at any of them.
async fn read_neighbours(
    ctx: &JobCtx,
    sweep: &Sweep<'_>,
    addresses: &[IpAddr],
    concurrency: usize,
) -> AppResult<()> {
    ctx.status("reading this machine's neighbour table");
    let context = sweep.context;
    let probes = context.probes.as_ref();
    let neighbours = ctx
        .race(async { Ok(Neighbours::read(probes).await) })
        .await?;
    let mut answered = HashSet::new();
    db::state(ctx.app()).amend_live(sweep.scan_id, |host| {
        identify::attach_mac(host, &neighbours);
        answered.insert(host.address.clone());
    });

    // Every probe, SNMP included, was already sent to them in the sweep and
    // went unanswered; only their names are left to ask, of the resolver.
    // Many at a time: a resolver that does not know an address may say so only
    // by letting the time run out.
    let (silent, answered_for): (Vec<_>, Vec<_>) = addresses
        .iter()
        .filter(|address| !answered.contains(&address.to_string()))
        .filter_map(|address| Some((*address, neighbours.answer_for(*address)?.clone())))
        .partition(|(_, neighbour)| neighbours.others(neighbour) == 0);
    if !answered_for.is_empty() {
        ctx.info(format!(
            "{} address(es) answered no probe and share a hardware address with others in this machine's neighbour table, so nothing shows that a host is there (a router or a VPN answers for whole networks like that): they are not in the list",
            answered_for.len()
        ));
    }
    let mut named = futures::stream::iter(silent)
        .map(|(address, neighbour)| silent_host(context, &neighbours, address, neighbour))
        .buffered(concurrency.clamp(1, LOOKUPS));
    while let Some(mut found) = ctx.race(async { Ok(named.next().await) }).await? {
        let (known, ignored) = (sweep.known, sweep.ignored);
        finish_find(
            ctx.app(),
            &mut found,
            known,
            ignored,
            "",
            "",
            &context.ports,
        );
        report(ctx, sweep.scan_id, sweep.streamed, found);
    }
    Ok(())
}

/// A host that only the neighbour table knows, and its name.
async fn silent_host(
    context: &Context,
    neighbours: &Neighbours,
    address: IpAddr,
    neighbour: Neighbour,
) -> Found {
    let mut found = Found {
        address: address.to_string(),
        alive: true,
        via: "arp".into(),
        found_at: util::now_ms(),
        ..Found::default()
    };
    found.say(
        "alive",
        "arp",
        format!(
            "{}, but has answered for its address on {}: this machine's neighbour table has it as `{}`",
            context.silence(address), neighbour.interface, neighbour.state
        ),
    );
    identify::attach_mac(&mut found, neighbours);
    identify::resolve_name(context, address, &mut found).await;
    found
}

/// The last steps every find goes through, whether it came from a sweep, the
/// neighbour table or a crawl. `tried` is the TCP ports that were actually
/// tried on it: none for a find nothing was sent to.
pub fn finish_find(
    app: &App,
    found: &mut Found,
    known: &Known,
    ignored: &HashSet<String>,
    site: &str,
    role: &str,
    tried: &[u16],
) {
    identify::match_profile(app, found);
    known.mark(found);
    found.ignored = ignored.contains(&found.address);
    identify::suggest(found, site, role, tried);
}

/// The lab consoles served on this machine, to tell where finds stand. A lab
/// feature that cannot say is no reason to keep the finds from the user: what
/// the inventory's records say of labs still holds. (A crawl, which sends
/// packets by the answer, does not start without one.)
async fn consoles_or_none(app: &App) -> Consoles {
    Consoles::served(app).await.unwrap_or_else(|error| {
        tracing::debug!(%error, "the served lab consoles could not be read");
        Consoles::default()
    })
}

/// Re-read what may have changed since the scan ran: what is in the inventory
/// now, and what the user has since chosen to ignore. A find is a record of
/// what answered, not of what Nocturne managed at the time. The names they
/// would get are given again too: `hosts` is every find of the scan, and which
/// names are shared shows only among all of them.
pub async fn refresh(app: &App, hosts: &mut [Found]) -> AppResult<()> {
    let known = Known::load(app, &consoles_or_none(app).await)?;
    let ignored = db::ignored_set(app)?;
    for host in hosts.iter_mut() {
        next_hop(host);
        inside_a_lab(&known, host);
        host.device_id = None;
        host.device_name = None;
        host.evidence
            .retain(|evidence| evidence.field != "device_id");
        known.mark(host);
        host.ignored = ignored.contains(&host.address);
    }
    identify::name_together(hosts);
    Ok(())
}

/// A find recorded when a crawl still wrote the network a next hop leads to
/// where the name of a neighbour goes. It is not what anything is called.
fn next_hop(host: &mut Found) {
    if let Some(told) = &mut host.told_by
        && told.protocol == "route"
        && told.prefix.is_empty()
    {
        told.prefix = std::mem::take(&mut told.reported_name);
    }
}

/// A find recorded before crawls kept lab addresses off the real network: a
/// lab device told us about it, yet it carries no `lab_id`, and what it says
/// answered came from the real network. The address is inside the lab all
/// the same, and must never be added as a device on the real network.
fn inside_a_lab(known: &Known, host: &mut Found) {
    if host.lab_id.is_some() {
        return;
    }
    let Some(told) = host.told_by.clone() else {
        return;
    };
    let Some(lab) = known.lab_of_device(&told.device_id) else {
        return;
    };
    host.lab_id = Some(lab.to_string());
    let address = host.address.clone();
    host.say(
        "lab_id",
        "lab",
        format!(
            "`{}` is a simulated device, so {address} exists only inside its lab. This find was recorded by an earlier version that probed it on the real network: whatever it says answered was not the lab",
            told.device_name
        ),
    );
}

pub async fn get(app: &App, params: &ScanGetParams) -> AppResult<ScanGet> {
    let scan = db::get_scan(app, &params.scan_id)?;
    let mut hosts = db::hosts(app, &params.scan_id)?;
    refresh(app, &mut hosts).await?;
    if params.only_new {
        hosts.retain(Found::is_new);
    }
    if let Some(query) = params
        .query
        .as_deref()
        .map(str::trim)
        .filter(|query| !query.is_empty())
    {
        hosts.retain(|host| util::matches_query(&haystack(host), query));
    }
    let total = hosts.len();
    let offset = match params.cursor.as_deref() {
        None | Some("") => 0,
        Some(cursor) => cursor
            .parse::<usize>()
            .map_err(|_| AppError::invalid("the cursor is the number of finds already received"))?,
    };
    let limit = params.limit.unwrap_or(1_000).clamp(1, 5_000) as usize;
    let hosts = hosts.into_iter().skip(offset).take(limit).collect();
    Ok(ScanGet { scan, hosts, total })
}

/// What a search looks through: everything the list of finds shows, so that
/// a word a person can read there is a word that finds the row.
fn haystack(host: &Found) -> String {
    let mut text = vec![host.address.clone(), host.suggested.name.clone()];
    text.extend(
        [
            &host.hostname,
            &host.device_name,
            &host.mac,
            &host.vendor,
            &host.ssh_banner,
        ]
        .into_iter()
        .flatten()
        .cloned(),
    );
    if let Some(snmp) = &host.snmp {
        text.extend(
            [&snmp.sys_name, &snmp.sys_descr]
                .into_iter()
                .flatten()
                .cloned(),
        );
    }
    if let Some(profile) = &host.profile {
        text.extend([profile.id.clone(), profile.name.clone()]);
    }
    if let Some(told) = &host.told_by {
        text.extend([
            told.device_name.clone(),
            told.reported_name.clone(),
            told.prefix.clone(),
        ]);
    }
    for port in &host.open_ports {
        text.extend([port.port.to_string(), port.service.clone()]);
        text.extend(port.banner.clone());
    }
    text.join(" ")
}

/// Forget scans and their finds, stopping any that still run.
pub fn delete(app: &App, params: &ScanDeleteParams) -> AppResult<Value> {
    // Id and what the scan covered, for each scan that was there to delete.
    let mut deleted: Vec<(String, String)> = Vec::new();
    let mut stopped: Vec<String> = Vec::new();
    for scan_id in &params.scan_ids {
        let scan = db::get_scan(app, scan_id).ok();
        // A scan that is still running is stopped first: deleting its record
        // while its job writes to it would resurrect it.
        if let Some(scan) = &scan
            && scan.state == "running"
            && !scan.job_id.is_empty()
            && jobs::cancel(app, &scan.job_id).is_ok()
        {
            stopped.push(scan.id.clone());
        }
        if db::delete_scan(app, scan_id)? {
            let targets = scan.map(|scan| scan.targets).unwrap_or_default();
            deleted.push((scan_id.clone(), targets));
        }
    }
    if !deleted.is_empty() {
        // A person reading the trail recognises a scan by what it covered;
        // the ids are there for whoever has to match it to a job.
        const NAMED: usize = 5;
        let mut named: Vec<String> = deleted
            .iter()
            .take(NAMED)
            .map(|(id, targets)| match targets.as_str() {
                "" => format!("`{id}`"),
                targets => format!("`{targets}`"),
            })
            .collect();
        if deleted.len() > NAMED {
            named.push(format!("{} more", deleted.len() - NAMED));
        }
        app.audit(
            "discovery.scan_delete",
            None,
            format!(
                "Deleted {} discovery scan(s): {}",
                deleted.len(),
                named.join(", ")
            ),
            json!({
                "scan_ids": deleted.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
                "targets": deleted.iter().map(|(_, targets)| targets.as_str()).collect::<Vec<_>>(),
                "stopped": stopped,
            }),
        );
    }
    app.publish(
        "discovery.scans_changed",
        &json!({"deleted": deleted.len()}),
    );
    Ok(json!({"deleted": deleted.len()}))
}

pub fn register(router: &mut Router) {
    router.add(
        "discovery.scan",
        |app: App, request: ScanRequest| async move { start(&app, request).await },
    );
    router.add(
        "discovery.scans",
        |app: App, params: ScansParams| async move {
            db::list_scans(&app, params.limit.unwrap_or(50).clamp(1, 500))
        },
    );
    router.add(
        "discovery.scan_get",
        |app: App, params: ScanGetParams| async move { get(&app, &params).await },
    );
    router.add(
        "discovery.scan_delete",
        |app: App, params: ScanDeleteParams| async move { delete(&app, &params) },
    );
}
