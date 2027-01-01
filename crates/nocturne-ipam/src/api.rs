//! The RPC surface and the one background task.
//!
//! Specification: `docs/dev/features/ipam.md`. Every method here is reachable
//! only through `App::rpc`, and every mutation is audited.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use nocturne_app::settings;
use nocturne_app::{App, AppBuilder, AppError, AppResult, Event, NoParams};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::addresses::{Reservation, Wanted};
use crate::dhcp::{self, Servers};
use crate::model::{
    Address, Conflict, DhcpServed, Facts, OneForMany, PrefixRow, Settings, Source, Taken, VlanRow,
};
use crate::net::{self, Addr};
use crate::prefixes::{self, Entry, PrefixInput, SplitRequest};
use crate::sync::SyncResult;
use crate::taken::{self, Claims, Missing};
use crate::{
    addresses, alerts, clock, collected, conflicts, db, history, holders, identity, labs,
    portability, reread, sync, vlans,
};

pub const SETTINGS_SECTION: &str = "ipam";

/// How long the watcher waits when the settings cannot be read at all.
const FALLBACK_DEBOUNCE: Duration = Duration::from_millis(1_500);

/// How long a list of conflicts looks for switch ports.
const PORTS_AT_MOST: Duration = Duration::from_millis(1_500);

pub fn config(app: &App) -> AppResult<Settings> {
    settings::get::<Settings>(app, SETTINGS_SECTION)
}

fn changed(app: &App, kinds: &[&str]) {
    app.publish("ipam.changed", &json!({"kinds": kinds}));
}

// ------------------------------------------------------------------ params

#[derive(Debug, Default, Deserialize)]
struct PrefixesParams {
    site: Option<String>,
    query: Option<String>,
    parent_id: Option<String>,
    /// `true` returns only the matching prefixes; the default keeps the
    /// ancestors of a match so the tree stays whole.
    #[serde(default)]
    flat: bool,
}

#[derive(Debug, Deserialize)]
struct GetPrefixParams {
    id: String,
    #[serde(default = "yes")]
    addresses: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
struct IdParams {
    id: String,
}

#[derive(Debug, Deserialize)]
struct SplitParams {
    id: String,
    new_len: Option<u8>,
    /// Host counts, either as numbers or as `{name, hosts}`.
    #[serde(default)]
    sizes: Vec<SizeInput>,
    /// Point-to-point links get a /31 rather than a /30.
    #[serde(default)]
    p2p31: bool,
    #[serde(default)]
    dry_run: bool,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum SizeInput {
    Hosts(u64),
    Named {
        #[serde(default)]
        name: String,
        hosts: u64,
    },
}

impl SizeInput {
    fn request(&self, index: usize) -> SplitRequest {
        match self {
            SizeInput::Hosts(hosts) => SplitRequest {
                name: format!("subnet {}", index + 1),
                hosts: *hosts,
            },
            SizeInput::Named { name, hosts } => SplitRequest {
                name: if name.is_empty() {
                    format!("subnet {}", index + 1)
                } else {
                    name.clone()
                },
                hosts: *hosts,
            },
        }
    }
}

#[derive(Debug, Deserialize)]
struct NextPrefixParams {
    parent_id: String,
    len: u8,
}

#[derive(Debug, Deserialize)]
struct NextAddressParams {
    prefix_id: String,
    #[serde(default = "one")]
    count: usize,
    #[serde(default)]
    skip_first: u64,
    /// All of them side by side, or none.
    #[serde(default)]
    together: bool,
}

fn one() -> usize {
    1
}

#[derive(Debug, Deserialize)]
struct AddressKeyParams {
    ip: String,
    #[serde(default)]
    scope: String,
}

#[derive(Debug, Deserialize)]
struct HistoryParams {
    #[serde(alias = "ip")]
    address: String,
    #[serde(default)]
    scope: String,
    /// The moment asked about, in milliseconds.
    at: Option<i64>,
    #[serde(default = "history_limit")]
    limit: usize,
}

fn history_limit() -> usize {
    history::LIMIT
}

#[derive(Debug, Deserialize)]
struct ReserveParams {
    prefix_id: String,
    ip: Option<String>,
    /// How many, side by side.
    #[serde(default = "one")]
    count: usize,
    #[serde(default)]
    hostname: String,
    #[serde(default)]
    description: String,
}

#[derive(Debug, Deserialize)]
struct SearchParams {
    query: String,
    #[serde(default = "search_limit")]
    limit: usize,
}

fn search_limit() -> usize {
    200
}

#[derive(Debug, Default, Deserialize)]
struct SyncParams {
    #[serde(default)]
    device_ids: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ReconcileParams {
    site: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ConflictsParams {
    /// Those somebody has put aside as well.
    #[serde(default)]
    include_dismissed: bool,
}

#[derive(Debug, Deserialize)]
struct DismissParams {
    id: String,
    /// For good when it is left out.
    days: Option<u32>,
    #[serde(default)]
    note: String,
    by: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LearnParams {
    #[serde(default)]
    device_ids: Vec<String>,
    /// Nothing is written unless this is explicitly `false`.
    #[serde(default = "yes")]
    dry_run: bool,
    #[serde(default)]
    include_arp: bool,
}

#[derive(Debug, Default, Deserialize)]
struct VlansParams {
    site: Option<String>,
    query: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ImportParams {
    #[serde(default = "csv_format")]
    format: String,
    kind: String,
    text: String,
    #[serde(default = "yes")]
    dry_run: bool,
}

fn csv_format() -> String {
    "csv".to_string()
}

#[derive(Debug, Deserialize)]
struct ExportParams {
    kind: String,
    #[serde(default = "csv_format")]
    format: String,
    /// Add the addresses only the network knows about, each labelled with
    /// where it was seen.
    #[serde(default)]
    include_observed: bool,
}

// ----------------------------------------------------------------- results

#[derive(Debug, Serialize)]
struct PrefixDetail {
    prefix: PrefixRow,
    addresses: Vec<Address>,
    free_ranges: Vec<crate::model::FreeRange>,
    /// Child blocks no child prefix covers.
    free_child_prefixes: Vec<String>,
    /// True when `addresses` is every address of the block (the grid); false
    /// when it is only the ones something is known about.
    grid: bool,
    /// What the free space does and does not mean.
    note: String,
    /// What is spoken for in here without answering, each with its reason.
    taken: Vec<Taken>,
    /// The devices of this block whose configuration could not be asked what
    /// else is.
    not_read: Vec<Missing>,
    /// The range, the gateway, the VLAN, the name servers, who hands out and
    /// how full it is: what somebody wrote down, and what the stored
    /// configurations say.
    facts: Facts,
    /// The networks in here a router hands out addresses in without it being
    /// known which.
    dhcp_not_read: Vec<DhcpServed>,
    /// The MACs that answer for so many addresses that they count as no
    /// holder of any of them.
    one_for_many: Vec<OneForMany>,
    /// The devices that could have seen anything in this block, and when they
    /// were last read.
    coverage: Vec<collected::DeviceCoverage>,
}

#[derive(Debug, Serialize)]
struct SearchResult {
    prefixes: Vec<PrefixRow>,
    addresses: Vec<Address>,
    vlans: Vec<VlanRow>,
}

#[derive(Debug, Serialize)]
struct Utilisation {
    prefix: String,
    prefix_id: String,
    util_pct: f32,
    util_known: bool,
    used: u32,
    usable_text: String,
}

#[derive(Debug, Serialize)]
struct Summary {
    prefixes: u64,
    prefixes_discovered: u64,
    /// Address *records*.
    addresses: u64,
    /// Sightings, which is a different number and a different thing.
    observations: u64,
    vlans: u64,
    utilisation: Vec<Utilisation>,
    /// Those somebody has put aside are not among them.
    conflicts: usize,
    conflicts_dismissed: usize,
    /// When the oldest and the newest of the tables behind all this were read
    /// from their devices.
    oldest_table: Option<i64>,
    newest_table: Option<i64>,
    /// Devices whose interfaces have never been collected: everything above
    /// is only as complete as this.
    devices_never_collected: u32,
    devices_total: u32,
    /// Why the clock of this computer is not believed, when it is not.
    #[serde(skip_serializing_if = "Option::is_none")]
    clock: Option<clock::Doubt>,
    /// What was moved because somebody said the clock is right, for as long
    /// as it can be taken back.
    #[serde(skip_serializing_if = "Option::is_none")]
    clock_moved: Option<clock::MovedRow>,
}

// ----------------------------------------------------------------- helpers

/// Times on record are other ones: work through the tables with them.
async fn after_the_clock(app: &App) -> AppResult<()> {
    let settings = config(app)?;
    let result = sync::sync(app, &settings, &[])?;
    clock::is_news(app, result.clock.is_some());
    changed(app, &["clock", "addresses", "prefixes", "conflicts"]);
    alerts::settle(app, &settings).await
}

/// Have the alerts follow what somebody has just changed, without making them
/// wait for it.
fn settle_later(app: &App) {
    let later = app.clone();
    app.spawn("ipam.alerts", async move {
        let settled = match config(&later) {
            Ok(settings) => alerts::settle(&later, &settings).await,
            Err(err) => Err(err),
        };
        if let Err(err) = settled {
            tracing::debug!(%err, "ipam: conflicts could not be told");
        }
    });
}

fn matches_prefix(entry: &Entry, query: &str) -> bool {
    let role = entry
        .prefix
        .role
        .and_then(|role| serde_json::to_value(role).ok())
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default();
    let haystack = format!(
        "{} {} {} {} {} {} {}",
        entry.prefix.cidr,
        entry.prefix.name,
        entry.prefix.description,
        entry.prefix.site.clone().unwrap_or_default(),
        entry
            .prefix
            .vlan_id
            .map(|vid| vid.to_string())
            .unwrap_or_default(),
        role,
        entry.prefix.tags.join(" ")
    );
    nocturne_app::util::matches_query(&haystack, query)
}

/// Is `entry` inside the subtree rooted at `root`?
fn in_subtree(entries: &[Entry], entry: &Entry, root: &str) -> bool {
    let mut current = entry.parent_id.clone();
    while let Some(id) = current {
        if id == root {
            return true;
        }
        current = entries
            .iter()
            .find(|candidate| candidate.prefix.id == id)
            .and_then(|candidate| candidate.parent_id.clone());
    }
    false
}

/// Say in the audit trail that a sync wrote blocks.
pub fn tell_sync(app: &App, result: &SyncResult) {
    if result.prefixes_added > 0 {
        app.audit(
            "ipam.sync",
            None,
            format!(
                "Discovered {} {} from collected interface addresses",
                result.prefixes_added,
                if result.prefixes_added == 1 {
                    "prefix"
                } else {
                    "prefixes"
                }
            ),
            json!({"prefixes_added": result.prefixes_added}),
        );
    }
    changed(app, &["addresses", "prefixes", "vlans", "conflicts"]);
}

/// How many of them a block names, the largest first.
const MOST_FOR_MANY: usize = 8;

/// The MACs that answer for many addresses of a block, and where they are.
///
/// Not the virtual MAC of a redundancy protocol: routers that use one group
/// number in every VLAN answer with it for all their gateways, and nobody has
/// to go and look who that is.
async fn one_for_many(app: &App, settings: &Settings, entry: &Entry) -> AppResult<Vec<OneForMany>> {
    let mut crowds = holders::crowds_in(app.store(), &entry.scope, &entry.net, conflicts::A_CROWD)?;
    crowds.retain(|crowd| {
        !settings.recognise_virtual_macs || conflicts::virtual_protocol(&crowd.stay.mac).is_none()
    });
    let deadline = Instant::now() + PORTS_AT_MOST;
    let mut found = Vec::new();
    for crowd in crowds.iter().take(MOST_FOR_MANY) {
        let mut who = identity::holder(app.store(), &crowd.stay)?;
        let holder = std::slice::from_mut(&mut who);
        identity::find_ports(app, &entry.scope, holder, Some(deadline)).await;
        found.push(OneForMany {
            who,
            addresses: crowd.addresses,
            here: crowd.here,
        });
    }
    Ok(found)
}

/// Look for the switch ports of the holders in some conflicts.
async fn find_ports(app: &App, conflicts: &mut [Conflict]) {
    // Every look goes through the MAC tables of all switches. Ten conflicts
    // are worth waiting for; at a hundred the list comes first.
    let deadline = Instant::now() + PORTS_AT_MOST;
    for conflict in conflicts {
        for side in &mut conflict.involved {
            if let Some(holder) = &mut side.holder {
                let holder = std::slice::from_mut(holder);
                identity::find_ports(app, &conflict.scope, holder, Some(deadline)).await;
            }
        }
    }
}

/// The addresses a search is about: those it found, and the one that was
/// typed, in every namespace that has a block for it.
fn keys_of(entries: &[Entry], found: &db::Found, typed: Option<&Addr>) -> Vec<(String, String)> {
    let mut keys: Vec<(String, String)> = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let of_records = found
        .records
        .iter()
        .map(|record| (record.scope.clone(), record.ip.clone()));
    let of_sightings = found
        .observations
        .iter()
        .map(|sighting| (sighting.scope.clone(), sighting.ip.clone()));
    let of_blocks = typed.iter().flat_map(|address| {
        entries
            .iter()
            .filter(|entry| entry.net.contains_addr(address))
            .map(|entry| (entry.scope.clone(), address.text.clone()))
    });
    for key in of_records.chain(of_sightings).chain(of_blocks) {
        if seen.insert(key.clone()) {
            keys.push(key);
        }
    }
    // Typed, and nothing anywhere knows it: the answer says so about the real
    // network, and not that nothing was found.
    if let Some(address) = typed
        && !keys.iter().any(|(_, ip)| *ip == address.text)
    {
        keys.push((String::new(), address.text.clone()));
    }
    keys
}

fn rows_for(
    app: &App,
    settings: &Settings,
    entries: &[Entry],
    chosen: &[usize],
) -> AppResult<Vec<PrefixRow>> {
    prefixes::rows(app, settings, entries, chosen)
}

// -------------------------------------------------------------------- init

pub fn init(builder: &mut AppBuilder) {
    builder.state(sync::SyncState::default());
    builder.state(clock::ClockState::default());
    builder.state(identity::Ports::default());
    builder.state(alerts::Alerts::default());
    settings::declare(builder, SETTINGS_SECTION, &Settings::default());
    // Without its tables the feature has nowhere to keep records or
    // evidence: failing here means a broken database, not a condition to
    // carry on with.
    db::init(builder.store()).expect("the ipam feature's tables can be created");
    let router = &mut builder.router;

    router.add(
        "ipam.prefixes",
        |app: App, params: PrefixesParams| async move {
            let settings = config(&app)?;
            let entries = prefixes::load(&app)?;
            let query = params.query.filter(|query| !query.trim().is_empty());
            let mut chosen: Vec<usize> = Vec::new();
            for (index, entry) in entries.iter().enumerate() {
                if let Some(site) = &params.site
                    && entry.prefix.site.as_deref() != Some(site.as_str())
                {
                    continue;
                }
                if let Some(parent) = &params.parent_id
                    && !in_subtree(&entries, entry, parent)
                {
                    continue;
                }
                if let Some(query) = &query
                    && !matches_prefix(entry, query)
                {
                    continue;
                }
                chosen.push(index);
            }
            if !params.flat {
                // Keep the ancestors of every match, so the tree a screen
                // draws is not missing its branches — but never above the
                // prefix the caller asked to look inside.
                let mut with_parents = chosen.clone();
                for index in &chosen {
                    let mut parent = entries[*index].parent_id.clone();
                    while let Some(id) = parent {
                        if let Some(position) =
                            entries.iter().position(|entry| entry.prefix.id == id)
                        {
                            let inside = params
                                .parent_id
                                .as_ref()
                                .map(|root| in_subtree(&entries, &entries[position], root))
                                .unwrap_or(true);
                            if !inside {
                                break;
                            }
                            if !with_parents.contains(&position) {
                                with_parents.push(position);
                            }
                            parent = entries[position].parent_id.clone();
                        } else {
                            break;
                        }
                    }
                }
                with_parents.sort_unstable();
                with_parents.dedup();
                chosen = with_parents;
            }
            rows_for(&app, &settings, &entries, &chosen)
        },
    );

    router.add(
        "ipam.prefix.get",
        |app: App, params: GetPrefixParams| async move {
            let settings = config(&app)?;
            let entries = prefixes::load(&app)?;
            let entry = prefixes::find(&entries, &params.id)?;
            let claims = Claims::in_block(app.store(), &entry.scope, &entry.net)?
                .planned(prefixes::inside(&entries, entry));
            let rows = if params.addresses {
                addresses::in_prefix(&app, &settings, entry, &entries, &claims)?
            } else {
                Vec::new()
            };
            let occupied = if params.addresses {
                addresses::occupied_in(&rows)
            } else {
                addresses::occupied_values(&app, &settings, &entry.scope, &entry.net)?
            };
            // What is handed out is not free to be given to a machine for
            // good.
            let servers = Servers::load(app.store(), &entry.scope, Some(&entry.net))?;
            let mut runs = taken::inside(&claims.joined(entry.net.family), &entry.net);
            runs.extend(dhcp::handed_out(&entries, entry, &servers));
            let grid = entry.net.total() <= u64::from(settings.grid_max_addresses);
            // The devices that could have seen anything in this block: one
            // range query, not one per device in the inventory.
            let inside = db::interfaces_in(app.store(), &entry.scope, &entry.net, 500)?;
            let seen_by: BTreeSet<&str> = inside
                .iter()
                .map(|observation| observation.device_id.as_str())
                .chain(rows.iter().flat_map(|address| {
                    address
                        .observations
                        .iter()
                        .map(|observation| observation.device_id.as_str())
                }))
                .collect();
            let coverage: Vec<collected::DeviceCoverage> = collected::harvest(&app, &[])?
                .coverage
                .into_iter()
                .filter(|row| seen_by.contains(row.device_id.as_str()))
                .collect();
            Ok(PrefixDetail {
                prefix: prefixes::row(&app, &settings, entry, &entries)?,
                addresses: rows,
                free_ranges: prefixes::free_ranges(
                    &entry.net,
                    &occupied,
                    &runs,
                    prefixes::FREE_RANGES,
                ),
                free_child_prefixes: prefixes::free_child_space(entry, &entries)?,
                grid,
                note: if grid {
                    "every address of the block is listed; free means that nobody wrote it down, nothing has answered on it and no stored configuration speaks for it or hands it out".to_string()
                } else {
                    "the block is too large to list address by address: only addresses with a record, a sighting or a reason to be taken are here".to_string()
                },
                taken: claims.list(),
                not_read: taken::missing(&app, &addresses::devices_in(&app, entry)?)?,
                facts: dhcp::facts(&app, &settings, &entries, entry)?,
                dhcp_not_read: servers.unknown(),
                one_for_many: one_for_many(&app, &settings, entry).await?,
                coverage,
            })
        },
    );

    router.add(
        "ipam.prefix.save",
        |app: App, params: PrefixInput| async move {
            let settings = config(&app)?;
            // Whether the block exists already is a look before a write, and a
            // sync that discovers it in between would make it twice.
            let saved = sync::alone(&app, || prefixes::save(&app, params, &settings))?;
            app.audit(
                "ipam.prefix.save",
                None,
                format!(
                    "{} prefix {}",
                    if saved.created { "Added" } else { "Updated" },
                    saved.prefix.prefix.cidr
                ),
                json!({
                    "prefix": saved.prefix.prefix.id,
                    "cidr": saved.prefix.prefix.cidr,
                    "warnings": saved.warnings,
                }),
            );
            changed(&app, &["prefixes"]);
            // A range, a limit or a gateway may be another one now.
            settle_later(&app);
            Ok(saved)
        },
    );

    router.add(
        "ipam.prefix.delete",
        |app: App, params: IdParams| async move {
            let deleted = sync::alone(&app, || prefixes::delete(&app, &params.id))?;
            if deleted.deleted {
                app.audit(
                    "ipam.prefix.delete",
                    None,
                    format!("Deleted prefix {}", deleted.cidr),
                    json!({
                        "prefix": params.id,
                        "children_reparented": deleted.children_reparented,
                        "addresses_repointed": deleted.addresses_repointed,
                    }),
                );
                changed(&app, &["prefixes", "addresses"]);
                settle_later(&app);
            }
            Ok(deleted)
        },
    );

    router.add(
        "ipam.prefix.split",
        |app: App, params: SplitParams| async move {
            let settings = config(&app)?;
            let entries = prefixes::load(&app)?;
            let entry = prefixes::find(&entries, &params.id)?;
            let requests: Vec<SplitRequest> = params
                .sizes
                .iter()
                .enumerate()
                .map(|(index, size)| size.request(index))
                .collect();
            let mut children =
                prefixes::plan_split(entry, params.new_len, &requests, params.p2p31)?;
            let mut created = 0;
            if !params.dry_run {
                for child in &mut children {
                    let input = PrefixInput {
                        cidr: Some(child.cidr.clone()),
                        name: (!child.name.is_empty()).then(|| child.name.clone()),
                        site: entry.prefix.site.clone(),
                        ..PrefixInput::default()
                    };
                    match sync::alone(&app, || prefixes::save(&app, input, &settings)) {
                        Ok(saved) => {
                            child.id = Some(saved.prefix.prefix.id);
                            created += 1;
                        }
                        Err(err) => child.skipped = Some(err.message),
                    }
                }
                if created > 0 {
                    app.audit(
                        "ipam.prefix.split",
                        None,
                        format!("Split {} into {created} prefixes", entry.prefix.cidr),
                        json!({"prefix": entry.prefix.id, "created": created}),
                    );
                    changed(&app, &["prefixes"]);
                }
            }
            Ok(json!({
                "parent": entry.prefix.cidr,
                "parent_id": entry.prefix.id,
                "dry_run": params.dry_run,
                "created": created,
                "children": children,
            }))
        },
    );

    router.add(
        "ipam.next_prefix",
        |app: App, params: NextPrefixParams| async move {
            let entries = prefixes::load(&app)?;
            let entry = prefixes::find(&entries, &params.parent_id)?;
            let next = prefixes::next_free_child(entry, &entries, params.len)?;
            Ok(json!({
                "parent": entry.prefix.cidr,
                "parent_id": entry.prefix.id,
                "len": params.len,
                "cidr": next,
                "free_space": prefixes::free_child_space(entry, &entries)?,
                "note": format!(
                    "nothing was created: this is where the next /{} inside {} would fit",
                    params.len, entry.prefix.cidr
                ),
            }))
        },
    );

    router.add(
        "ipam.next_address",
        |app: App, params: NextAddressParams| async move {
            let settings = config(&app)?;
            let entries = prefixes::load(&app)?;
            let entry = prefixes::find(&entries, &params.prefix_id)?;
            addresses::next_free(
                &app,
                &settings,
                &entries,
                entry,
                Wanted {
                    count: params.count,
                    skip_first: params.skip_first,
                    together: params.together,
                },
            )
        },
    );

    router.add(
        "ipam.address.save",
        |app: App, params: addresses::AddressInput| async move {
            let settings = config(&app)?;
            let saved = sync::alone(&app, || addresses::save(&app, &settings, params))?;
            app.audit(
                "ipam.address.save",
                saved.address.device_id.as_deref(),
                format!(
                    "{} address record {}",
                    if saved.created { "Added" } else { "Updated" },
                    saved.address.ip
                ),
                json!({"ip": saved.address.ip, "status": saved.address.status, "warnings": saved.warnings}),
            );
            changed(&app, &["addresses"]);
            Ok(saved)
        },
    );

    router.add(
        "ipam.address.delete",
        |app: App, params: AddressKeyParams| async move {
            let deleted = sync::alone(&app, || addresses::delete(&app, &params.scope, &params.ip))?;
            if deleted.deleted {
                app.audit(
                    "ipam.address.delete",
                    None,
                    format!("Deleted the address record for {}", deleted.ip),
                    json!({"ip": deleted.ip, "observations_left": deleted.observations_left}),
                );
                changed(&app, &["addresses"]);
            }
            Ok(deleted)
        },
    );

    router.add(
        "ipam.address.reserve",
        |app: App, params: ReserveParams| async move {
            let settings = config(&app)?;
            let wish = Reservation {
                prefix_id: params.prefix_id.clone(),
                ip: params.ip,
                count: params.count,
                hostname: params.hostname.clone(),
                description: params.description,
            };
            // Two people who ask at one moment would both be given the first
            // free address, and the second would write over the first.
            let saved = sync::alone(&app, || addresses::reserve(&app, &settings, &wish))?;
            let ips: Vec<&str> = saved.addresses.iter().map(|row| row.ip.as_str()).collect();
            app.audit(
                "ipam.address.reserve",
                None,
                format!(
                    "Reserved {}{}",
                    match ips.as_slice() {
                        [first, .., last] => format!("{} addresses, {first} to {last}", ips.len()),
                        _ => saved.address.ip.clone(),
                    },
                    if params.hostname.is_empty() {
                        String::new()
                    } else {
                        format!(" for {}", params.hostname)
                    }
                ),
                json!({"ip": saved.address.ip, "addresses": ips, "prefix": params.prefix_id}),
            );
            changed(&app, &["addresses"]);
            Ok(saved)
        },
    );

    router.add(
        "ipam.address.get",
        |app: App, params: AddressKeyParams| async move {
            let settings = config(&app)?;
            let address = net::addr(&params.ip)?;
            let entries = prefixes::load(&app)?;
            let entry = prefixes::containing(&entries, &params.scope, &address);
            let row = addresses::row_of(&app, &settings, &entries, &params.scope, &address)?;
            if !row.documented && !row.observed && row.taken.is_empty() && entry.is_none() {
                return Err(AppError::new(
                    "not_found",
                    format!(
                        "Nothing is known about {}: no block contains it, nobody has documented it and nothing has answered on it",
                        address.text
                    ),
                ));
            }
            let prefix = match entry {
                Some(entry) => Some(prefixes::row(&app, &settings, entry, &entries)?),
                None => None,
            };
            let record = db::record(app.store(), &params.scope, &address.text)?;
            let mut about = conflicts::about(
                &app,
                &settings,
                &entries,
                &params.scope,
                &address,
                record.as_ref(),
            )?;
            find_ports(&app, &mut about).await;
            Ok(json!({
                "address": row,
                "prefix": prefix,
                "conflicts": about,
                "handed_out_by": dhcp::handed_out_by(app.store(), &params.scope, &address)?,
            }))
        },
    );

    router.add(
        "ipam.address.history",
        |app: App, params: HistoryParams| async move {
            let settings = config(&app)?;
            let address = net::addr(&params.address)?;
            let entries = prefixes::load(&app)?;
            let mut history = history::of(
                &app,
                &settings,
                &entries,
                &params.scope,
                &address,
                params.at,
                params.limit,
            )?;
            // Where somebody is now is worth knowing of those who have it and
            // of those who are asked about. A port for every phone that ever
            // had the address would read all tables of all switches for each.
            for holder in history.holders.iter_mut().filter(|holder| holder.current) {
                let holder = std::slice::from_mut(holder);
                identity::find_ports(&app, &params.scope, holder, None).await;
            }
            if let Some(at) = &mut history.at {
                identity::find_ports(&app, &params.scope, &mut at.holders, None).await;
            }
            Ok(history)
        },
    );

    router.add("ipam.search", |app: App, params: SearchParams| async move {
        let settings = config(&app)?;
        let entries = prefixes::load(&app)?;
        let query = params.query.trim().to_string();
        if query.is_empty() {
            return Err(AppError::invalid("a search needs something to look for"));
        }
        let found = db::search(app.store(), &query, params.limit)?;

        // An address finds its record *and* the prefix that contains it.
        let mut chosen: Vec<usize> = Vec::new();
        let typed = net::addr(&query).ok();
        for (index, entry) in entries.iter().enumerate() {
            let hit = matches_prefix(entry, &query)
                || typed
                    .as_ref()
                    .is_some_and(|address| entry.net.contains_addr(address));
            if hit {
                chosen.push(index);
            }
        }
        let keys = keys_of(&entries, &found, typed.as_ref());
        Ok(SearchResult {
            prefixes: rows_for(&app, &settings, &entries, &chosen)?,
            addresses: addresses::rows_of(&app, &settings, &entries, &keys)?,
            vlans: vlans::rows(&app, None, Some(&query))?,
        })
    });

    router.add("ipam.sync", |app: App, params: SyncParams| async move {
        let settings = config(&app)?;
        let result = sync::sync(&app, &settings, &params.device_ids)?;
        if clock::is_news(&app, result.clock.is_some()) {
            changed(&app, &["clock"]);
        }
        tell_sync(&app, &result);
        alerts::settle(&app, &settings).await?;
        Ok(result)
    });

    router.add("ipam.reread", |app: App, params: SyncParams| async move {
        let settings = config(&app)?;
        reread::start(&app, settings, &params.device_ids).await
    });

    router.add(
        "ipam.reconcile",
        |app: App, params: ReconcileParams| async move {
            let settings = config(&app)?;
            sync::reconcile(&app, &settings, params.site.as_deref())
        },
    );

    router.add("ipam.learn", |app: App, params: LearnParams| async move {
        let settings = config(&app)?;
        let plan = sync::learn(
            &app,
            &settings,
            &params.device_ids,
            params.dry_run,
            params.include_arp,
        )?;
        if !params.dry_run {
            app.audit(
                "ipam.learn",
                None,
                format!(
                    "Learned {} prefixes, {} addresses and {} VLANs from collected data",
                    plan.created_prefixes, plan.created_addresses, plan.created_vlans
                ),
                json!({
                    "prefixes": plan.created_prefixes,
                    "addresses": plan.created_addresses,
                    "vlans": plan.created_vlans,
                }),
            );
            changed(&app, &["prefixes", "addresses", "vlans"]);
        }
        Ok(plan)
    });

    router.add(
        "ipam.conflicts",
        |app: App, params: ConflictsParams| async move {
            let settings = config(&app)?;
            let entries = prefixes::load(&app)?;
            let report = conflicts::detect(&app, &settings, &entries)?;
            let mut found = if params.include_dismissed {
                report.conflicts
            } else {
                report.open()
            };
            find_ports(&app, &mut found).await;
            Ok::<Vec<Conflict>, AppError>(found)
        },
    );

    router.add(
        "ipam.conflict.dismiss",
        |app: App, params: DismissParams| async move {
            let settings = config(&app)?;
            let entries = prefixes::load(&app)?;
            let conflict = conflicts::dismiss(
                &app,
                &settings,
                &entries,
                &params.id,
                params.days,
                &params.note,
                params.by.as_deref(),
            )?;
            let mut found = [conflict];
            find_ports(&app, &mut found).await;
            let [conflict] = found;
            app.audit(
                "ipam.conflict.dismiss",
                None,
                format!(
                    "Put the conflict about {} aside {}{}",
                    conflict.subject,
                    match params.days {
                        Some(1) => "for a day".to_string(),
                        Some(days) => format!("for {days} days"),
                        None => "for good".to_string(),
                    },
                    match conflict
                        .dismissed
                        .as_ref()
                        .and_then(|aside| aside.by.as_ref())
                    {
                        Some(by) => format!(" ({by})"),
                        None => String::new(),
                    }
                ),
                json!({"conflict": conflict.id, "days": params.days, "note": params.note}),
            );
            changed(&app, &["conflicts"]);
            alerts::settle(&app, &settings).await?;
            Ok(conflict)
        },
    );

    router.add(
        "ipam.conflict.reopen",
        |app: App, params: IdParams| async move {
            let settings = config(&app)?;
            let reopened = conflicts::reopen(&app, &params.id)?;
            if reopened {
                app.audit(
                    "ipam.conflict.reopen",
                    None,
                    "Took a conflict up again that was put aside",
                    json!({"conflict": params.id}),
                );
                changed(&app, &["conflicts"]);
                alerts::settle(&app, &settings).await?;
            }
            Ok(json!({"reopened": reopened}))
        },
    );

    router.add("ipam.vlans", |app: App, params: VlansParams| async move {
        vlans::rows(&app, params.site.as_deref(), params.query.as_deref())
    });

    router.add(
        "ipam.vlan.save",
        |app: App, params: vlans::VlanInput| async move {
            let row = vlans::save(&app, params)?;
            app.audit(
                "ipam.vlan.save",
                None,
                format!("Saved VLAN {} ({})", row.vlan.vid, row.vlan.name),
                json!({"vlan": row.vlan.id, "vid": row.vlan.vid}),
            );
            changed(&app, &["vlans"]);
            Ok(row)
        },
    );

    router.add(
        "ipam.vlan.delete",
        |app: App, params: IdParams| async move {
            let (deleted, record) = vlans::delete(&app, &params.id)?;
            if deleted {
                app.audit(
                    "ipam.vlan.delete",
                    None,
                    format!("Deleted VLAN {}", record.vid),
                    json!({"vlan": record.id, "vid": record.vid}),
                );
                changed(&app, &["vlans"]);
            }
            Ok(json!({"deleted": deleted, "vid": record.vid}))
        },
    );

    router.add("ipam.import", |app: App, params: ImportParams| async move {
        if !params.format.trim().eq_ignore_ascii_case("csv") {
            return Err(AppError::invalid(format!(
                "`{}` is not an import format (csv)",
                params.format
            )));
        }
        let settings = config(&app)?;
        let result = sync::alone(&app, || {
            portability::import(&app, &params.kind, &params.text, params.dry_run, &settings)
        })?;
        if !params.dry_run && (result.created > 0 || result.updated > 0) {
            app.audit(
                "ipam.import",
                None,
                format!(
                    "Imported {} {} ({} new, {} updated)",
                    result.created + result.updated,
                    params.kind,
                    result.created,
                    result.updated
                ),
                json!({"kind": params.kind, "created": result.created, "updated": result.updated}),
            );
            changed(&app, &[params.kind.as_str()]);
        }
        Ok(result)
    });

    router.add("ipam.export", |app: App, params: ExportParams| async move {
        if !params.format.trim().eq_ignore_ascii_case("csv") {
            return Err(AppError::invalid(format!(
                "`{}` is not an export format (csv)",
                params.format
            )));
        }
        let text = portability::export(&app, &params.kind, params.include_observed)?;
        Ok(json!({"kind": params.kind, "format": "csv", "text": text}))
    });

    router.add("ipam.summary", |app: App, _: NoParams| async move {
        let settings = config(&app)?;
        let entries = prefixes::load(&app)?;
        let mut utilisation: Vec<Utilisation> = Vec::new();
        let all: Vec<usize> = (0..entries.len()).collect();
        for row in prefixes::rows(&app, &settings, &entries, &all)? {
            if row.util_known && row.used + row.reserved > 0 {
                utilisation.push(Utilisation {
                    prefix: row.prefix.cidr.clone(),
                    prefix_id: row.prefix.id.clone(),
                    util_pct: row.util_pct,
                    util_known: row.util_known,
                    used: row.used,
                    usable_text: row.usable_text.clone(),
                });
            }
        }
        utilisation.sort_by(|a, b| {
            b.util_pct
                .partial_cmp(&a.util_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        utilisation.truncate(10);
        let coverage = collected::harvest(&app, &[])?.coverage;
        let tables = || {
            coverage
                .iter()
                .flat_map(|row| [row.interfaces_at, row.arp_at])
                .flatten()
        };
        let report = conflicts::detect(&app, &settings, &entries)?;
        let open = report.open().len();
        Ok(Summary {
            prefixes: u64::try_from(entries.len()).unwrap_or(u64::MAX),
            prefixes_discovered: u64::try_from(
                entries
                    .iter()
                    .filter(|entry| entry.prefix.source == Source::Discovered)
                    .count(),
            )
            .unwrap_or(u64::MAX),
            addresses: db::count_records(app.store())?,
            observations: db::count_observations(app.store())?,
            vlans: app.store().count(db::VLANS)?,
            utilisation,
            conflicts: open,
            conflicts_dismissed: report.conflicts.len() - open,
            oldest_table: tables().min(),
            newest_table: tables().max(),
            devices_never_collected: u32::try_from(
                coverage
                    .iter()
                    .filter(|row| row.interfaces_at.is_none())
                    .count(),
            )
            .unwrap_or(u32::MAX),
            devices_total: u32::try_from(coverage.len()).unwrap_or(u32::MAX),
            clock: clock::look(&app)?.doubt,
            clock_moved: clock::moved(&app)?,
        })
    });

    router.add("ipam.clock.confirm", |app: App, _: NoParams| async move {
        let moved = clock::confirm(&app)?;
        app.audit(
            "ipam.clock.confirm",
            None,
            "Said that this computer's clock is right: later times on record were moved back",
            json!({"by_ms": moved.by_ms, "holders": moved.holders, "readings": moved.readings}),
        );
        after_the_clock(&app).await?;
        Ok(moved)
    });

    router.add("ipam.clock.undo", |app: App, _: NoParams| async move {
        let moved = clock::undo(&app)?;
        app.audit(
            "ipam.clock.undo",
            None,
            "Took back that this computer's clock was right: the moved times are as they were",
            json!({"by_ms": moved.by_ms, "holders": moved.holders, "readings": moved.readings}),
        );
        after_the_clock(&app).await?;
        Ok(moved)
    });

    builder.on_start(|app| {
        let events = app.subscribe();
        app.spawn("ipam.watcher", watcher(app.clone(), events));
    });
}

/// What has happened since the watcher last worked, and what it asks for.
#[derive(Debug, Default)]
struct Pending {
    /// Tables with addresses in them were collected.
    sync: bool,
    /// MAC tables were: whoever is plugged in somewhere may have moved.
    ports: bool,
    /// Devices whose stored configuration is another one.
    configurations: BTreeSet<String>,
    /// Devices that left the inventory.
    gone: BTreeSet<String>,
    /// Labs that were deleted.
    labs_gone: BTreeSet<String>,
    /// A lab is new or has another name.
    labs: bool,
    /// Events were missed: whatever they said has to be found out.
    everything: bool,
}

impl Pending {
    /// Take one event in. `false` when it has nothing to do with addresses.
    fn note(&mut self, event: &Event) -> bool {
        let text = |field: &str| event.payload[field].as_str().map(str::to_string);
        match event.topic.as_str() {
            "collect.updated" => {
                // Most of what is collected is health, once a minute from
                // every device, and says nothing about addresses.
                let kinds = event.payload["kinds"].as_array();
                let any = |wanted: &[&str]| {
                    kinds.is_none_or(|kinds| {
                        kinds
                            .iter()
                            .any(|kind| wanted.iter().any(|name| kind == name))
                    })
                };
                let (sync, ports) = (any(&["interfaces", "arp", "vlans"]), any(&["mac_table"]));
                self.sync |= sync;
                self.ports |= ports;
                return sync || ports;
            }
            "config.first_backup" | "config.changed" => {
                self.configurations.extend(text("device_id"));
            }
            "devices.changed" if event.payload["change"] == "deleted" => {
                self.gone.extend(
                    event.payload["ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|id| id.as_str().map(str::to_string)),
                );
            }
            "labs.changed" if event.payload["reason"] == "deleted" => {
                self.labs_gone.extend(text("lab_id"));
            }
            "labs.changed" => self.labs = true,
            // Whether anybody wants alerts is asked each time they are
            // settled, which happens whatever else there is to do.
            "settings.changed" if event.payload["section"] == SETTINGS_SECTION => {}
            _ => return false,
        }
        true
    }

    /// Do what it asks for. Answers with what has changed on the screen.
    async fn work(self, app: &App) -> Vec<&'static str> {
        let mut kinds: Vec<&'static str> = Vec::new();
        let store = app.store();
        if self.ports {
            identity::forget_ports(app);
        }
        for id in &self.gone {
            let forgotten = db::forget_device(store, id).and_then(|removed| {
                // Who had an address on it stays known; nobody reads it on.
                holders::nobody_looks(store, id)?;
                taken::forget(store, id)?;
                Ok(removed)
            });
            match forgotten {
                Ok(removed) if removed > 0 => kinds.extend(["addresses", "conflicts"]),
                Ok(_) => {}
                Err(err) => tracing::debug!(%err, "ipam: a deleted device's sightings stayed"),
            }
        }
        if self.everything {
            kinds.extend(sweep(app).await);
        } else if self.labs && labs::look(app).await.is_some_and(|there| there.renamed) {
            kinds.extend(["prefixes", "vlans"]);
        }
        for lab_id in &self.labs_gone {
            match labs::forget(app, lab_id) {
                Ok((lab, cleared)) => {
                    tell_lab(app, &lab, &cleared);
                    kinds.extend(["prefixes", "addresses", "vlans", "conflicts"]);
                }
                Err(err) => tracing::warn!(%err, "ipam: a deleted lab's blocks stayed"),
            }
        }
        let settings = match config(app) {
            Ok(settings) => settings,
            Err(err) => {
                tracing::debug!(%err, "ipam: its settings could not be read");
                return kinds;
            }
        };
        if (self.sync || self.everything) && settings.sync_on_collect {
            match sync::sync(app, &settings, &[]) {
                Ok(result) => {
                    if clock::is_news(app, result.clock.is_some()) {
                        kinds.push("clock");
                    }
                    if result.tables_new > 0 || result.addresses_aged_out > 0 {
                        kinds.extend(["addresses", "conflicts", "prefixes"]);
                    }
                    if result.prefixes_added > 0 {
                        kinds.push("prefixes");
                    }
                }
                Err(err) => tracing::debug!(%err, "ipam: collected data could not be read"),
            }
        } else if self.everything || !self.configurations.is_empty() {
            // A sync reads the configurations as well; without one they are
            // read for their own sake.
            let ids: Vec<String> = if self.everything {
                Vec::new()
            } else {
                self.configurations.into_iter().collect()
            };
            match taken::refresh(app, &ids) {
                Ok(true) => kinds.extend(["addresses", "prefixes", "conflicts"]),
                Ok(false) => {}
                Err(err) => tracing::debug!(%err, "ipam: stored configurations could not be read"),
            }
        }
        if let Err(err) = alerts::settle(app, &settings).await {
            tracing::debug!(%err, "ipam: conflicts could not be told");
        }
        kinds
    }
}

/// Take away what labs left behind that went while nobody was listening.
async fn sweep(app: &App) -> Vec<&'static str> {
    match labs::sweep(app).await {
        Ok(gone) if gone.is_empty() => Vec::new(),
        Ok(gone) => {
            for (lab, cleared) in &gone {
                tell_lab(app, lab, cleared);
            }
            vec!["prefixes", "addresses", "vlans", "conflicts"]
        }
        Err(err) => {
            tracing::debug!(%err, "ipam: what deleted labs left behind could not be looked for");
            Vec::new()
        }
    }
}

fn tell_lab(app: &App, lab: &crate::model::LabName, cleared: &labs::Cleared) {
    if !cleared.is_nothing() {
        app.audit(
            "ipam.lab.gone",
            None,
            labs::told(lab, cleared),
            json!({"lab": lab.id, "cleared": cleared}),
        );
    }
}

/// Follow what is collected, backed up, built and deleted, once it has
/// stopped arriving.
async fn watcher(app: App, mut events: tokio::sync::broadcast::Receiver<Event>) {
    use tokio::sync::broadcast::error::RecvError;

    // What was missed while the application was closed: a lab deleted by a
    // version that did not listen, a configuration stored before addresses
    // were read out of it, a conflict that ended.
    let mut pending = Pending {
        everything: true,
        ..Pending::default()
    };
    loop {
        let mut kinds = std::mem::take(&mut pending).work(&app).await;
        if !kinds.is_empty() {
            kinds.sort_unstable();
            kinds.dedup();
            changed(&app, &kinds);
        }
        while !match events.recv().await {
            Ok(event) => pending.note(&event),
            Err(RecvError::Lagged(_)) => {
                pending.everything = true;
                true
            }
            Err(RecvError::Closed) => return,
        } {}
        // Everything that arrives while the dust settles is the same change.
        let settle = tokio::time::sleep(
            config(&app)
                .map(|settings| Duration::from_millis(u64::from(settings.sync_delay_ms)))
                .unwrap_or(FALLBACK_DEBOUNCE),
        );
        tokio::pin!(settle);
        loop {
            tokio::select! {
                () = &mut settle => break,
                received = events.recv() => match received {
                    Ok(event) => {
                        pending.note(&event);
                    }
                    Err(RecvError::Lagged(_)) => pending.everything = true,
                    Err(RecvError::Closed) => return,
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_reading_with_addresses_in_it_works_the_tables_through_again() {
        let read = |kinds: serde_json::Value| {
            let mut pending = Pending::default();
            let concerns = pending.note(&Event {
                topic: "collect.updated".to_string(),
                payload: json!({"device_id": "d1", "kinds": kinds}),
                at: 1,
            });
            (concerns, pending.sync, pending.ports)
        };
        assert_eq!(read(json!(["health", "facts"])), (false, false, false));
        assert_eq!(read(json!(["health", "arp"])), (true, true, false));
        assert_eq!(read(json!(["interfaces"])), (true, true, false));
        assert_eq!(read(json!(["mac_table"])), (true, false, true));
    }

    #[test]
    fn a_size_list_takes_numbers_or_names() {
        let sizes: Vec<SizeInput> =
            serde_json::from_value(json!([500, {"name": "voice", "hosts": 100}])).unwrap();
        let requests: Vec<SplitRequest> = sizes
            .iter()
            .enumerate()
            .map(|(index, size)| size.request(index))
            .collect();
        assert_eq!(
            requests
                .iter()
                .map(|request| (request.name.as_str(), request.hosts))
                .collect::<Vec<_>>(),
            [("subnet 1", 500), ("voice", 100)]
        );
    }

    #[test]
    fn unknown_statuses_and_formats_are_refused_not_guessed() {
        let params: Result<ImportParams, _> =
            serde_json::from_value(json!({"kind": "prefixes", "text": "cidr\n10.0.0.0/8"}));
        let params = params.expect("defaults");
        assert!(params.dry_run, "an import previews unless told otherwise");
        assert_eq!(params.format, "csv");
        let learn: LearnParams = serde_json::from_value(json!({})).unwrap();
        assert!(learn.dry_run, "learning previews unless told otherwise");
        assert!(!learn.include_arp);
        assert_eq!(
            serde_json::to_value(crate::model::Status::Free).unwrap(),
            json!("free")
        );
    }
}
