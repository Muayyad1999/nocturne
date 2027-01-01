//! Running the checks: once by hand, and automatically after every collection.
//!
//! A scan loads the world once, runs every enabled check over it, folds the
//! results into the ledger, and writes a coverage report. It takes no
//! decisions of its own: what is a finding is each check's business, and what
//! happens to a finding afterwards is the ledger's.
//!
//! Scans are serialised — two at once would race on the ledger and do the
//! same work twice — and the automatic one is debounced, because collecting
//! from forty devices publishes forty events in a few seconds and they want
//! to be one scan.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use nocturne_app::{App, AppError, AppResult, inventory, jobs};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::{Duration, Instant};

use crate::alerts::{self, After};
use crate::catalogue::{self, Check};
use crate::checks;
use crate::db::{self, Examined};
use crate::links;
use crate::model::{Category, Finding, Insight, Severity, State};
use crate::readings;
use crate::report::CheckReport;
use crate::settings::{self, Problem, Settings};
use crate::words;
use crate::world::{self, AppliedChange, LoadRequest, QosRead, Saved, World};

/// How the reason of a check that a setting kept from running begins. A
/// scan limited to other checks keeps a check's last row only if that row
/// is what the check said when it ran, which this is not.
const COULD_NOT_RUN: &str = "it could not run, because a setting it reads cannot be used";

/// How many changes are asked for at a time, which is the most `changes.list`
/// gives: it cuts a larger number down, and the page would look like the last.
const CHANGES_PAGE: usize = 500;
/// More pages than anybody has changes for. What is still full after them does
/// not page at all.
const CHANGES_PAGES: usize = 200;
/// The same two figures for the classes of `monitor.qos`.
const QOS_PAGE: usize = 5_000;
const QOS_PAGES: usize = 50;

/// The automatic scan waits for the collecting to pause, but not for ever: a
/// network that is polled all the time never pauses. This many delays after
/// the first event, and never more than a minute, it runs all the same.
const PATIENCE: u32 = 12;
const PATIENCE_MAX: Duration = Duration::from_secs(60);

/// What a switched-off check found when somebody ran it by hand is kept for
/// this long after it was last seen.
const BY_HAND_MS: i64 = 86_400_000;

/// Scans in progress, and devices waiting for the next automatic one.
#[derive(Default)]
pub struct ScanState {
    running: tokio::sync::Mutex<()>,
    pub(crate) last_coverage: Mutex<Option<Arc<Coverage>>>,
}

/// What a check could and could not decide, per scan.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckCoverage {
    pub check: String,
    pub title: String,
    pub category: Category,
    pub enabled: bool,
    /// Devices the check reached a verdict for.
    pub evaluated: usize,
    /// Devices it could not decide for.
    pub skipped: usize,
    pub findings: usize,
    /// Why it could not decide, worst first: `(reason, devices)`.
    pub reasons: Vec<Reason>,
    /// When the newest scan this row is from ran. What a check said about a
    /// device stands until a scan asks it about that device again, so the
    /// rows of one coverage — and the devices of one row — need not all be
    /// from the same scan.
    #[serde(default)]
    pub scanned_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reason {
    pub reason: String,
    pub devices: usize,
}

/// What is known about the whole network: what every check could say about
/// every device, the last time a scan asked it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Coverage {
    /// When the last scan ran, of whatever extent.
    pub scanned_at: i64,
    /// Every device the scans cover.
    pub devices: usize,
    /// How many of them the last scan looked at: one, after most collections.
    #[serde(default)]
    pub scanned: usize,
    /// When a scan last asked every enabled check about every device.
    #[serde(default)]
    pub full_at: Option<i64>,
    /// The oldest answer in the rows below.
    #[serde(default)]
    pub oldest_at: Option<i64>,
    /// How the links the link-based checks used were worked out.
    pub link_source: String,
    pub links: usize,
    pub checks: Vec<CheckCoverage>,
    /// Features that were not there, and the checks that wanted them.
    pub missing_sources: Vec<String>,
    pub took_ms: u64,
    /// Stored settings this scan could not use: each took its default, and
    /// the checks that read one did not run.
    #[serde(default)]
    pub settings_problems: Vec<Problem>,
}

/// What a scan did, as the job result and the event payload.
#[derive(Clone, Debug, Serialize)]
pub struct Summary {
    pub devices: usize,
    pub opened: usize,
    pub resolved: usize,
    pub open: usize,
    pub findings: usize,
    pub checks_run: usize,
    pub took_ms: u64,
    /// As in the coverage.
    pub settings_problems: Vec<Problem>,
}

/// Turn a check's [`Finding`] into the insight the ledger keeps.
pub(crate) fn to_insight(
    finding: &Finding,
    category: Category,
    severity: Severity,
    device: &str,
    lab: bool,
    now: i64,
) -> Insight {
    Insight {
        id: finding.id(),
        check: finding.check.to_string(),
        category,
        severity,
        device_id: finding.device_id.clone(),
        device: device.to_string(),
        subject: finding.subject.clone(),
        title: finding.title.clone(),
        detail: finding.detail.clone(),
        evidence: finding.evidence.clone(),
        suggestion: finding.suggestion.clone(),
        related: finding.related.clone(),
        state: State::Open,
        first_seen: now,
        last_seen: now,
        resolved_at: None,
        ended: None,
        not_found_at: None,
        not_found_in: Vec::new(),
        dismissed_until: None,
        dismissed_at: None,
        dismiss_note: None,
        lab,
        occurrences: 1,
    }
}

const SWITCHED_OFF: &str = "the check is switched off";

/// The row of a check that did not run in this scan, for one reason given
/// for every device.
fn not_run(
    check: &Check,
    devices: usize,
    now: i64,
    enabled: bool,
    reasons: Vec<String>,
) -> CheckCoverage {
    CheckCoverage {
        check: check.id.to_string(),
        title: check.title.to_string(),
        category: check.category,
        enabled,
        evaluated: 0,
        skipped: devices,
        findings: 0,
        reasons: reasons
            .into_iter()
            .map(|reason| Reason { reason, devices })
            .collect(),
        scanned_at: now,
    }
}

/// A check whose settings cannot all be used: one reason per bad setting.
/// It is not switched off — whether it is meant to run is the user's — so it
/// counts as on and as having evaluated nothing.
fn could_not_run(check: &Check, world: &World, problems: &[Problem]) -> CheckCoverage {
    let reasons = problems
        .iter()
        .map(|problem| format!("{COULD_NOT_RUN}: {}", problem.message))
        .collect();
    not_run(check, world.devices.len(), world.now, true, reasons)
}

/// What a check said the last time a scan ran it, in a coverage from before
/// its answers were kept device by device. Only a row of the check having
/// run: one that said it was switched off, or that a setting kept it from
/// running, is about the settings of then, and they may have changed since.
fn last_said(check: &Check, previous: Option<&Coverage>) -> Option<CheckCoverage> {
    let previous = previous?;
    let row = previous.checks.iter().find(|row| row.check == check.id)?;
    if !row.enabled
        || row
            .reasons
            .iter()
            .any(|reason| reason.reason.starts_with(COULD_NOT_RUN))
    {
        return None;
    }
    Some(row.clone())
}

/// What a scan makes of one check.
enum Part {
    /// It runs.
    Runs,
    SwitchedOff,
    /// A setting it reads cannot be used.
    Unusable(Vec<Problem>),
    /// The scan was limited to other checks.
    LeftOut,
}

/// `only` names the checks to run, switched off or not: the operator is
/// explicit.
fn part_of(check: &Check, settings: &Settings, only: &[String]) -> Part {
    let problems = settings.problems_for(check);
    let switched_off = settings.switch_readable(check.id) && !settings.enabled(check.id);
    let asked = if only.is_empty() {
        !switched_off
    } else {
        only.iter().any(|id| id == check.id)
    };
    match (asked, switched_off, problems.is_empty()) {
        (false, true, _) => Part::SwitchedOff,
        // Run on a default nobody chose, it would answer the wrong question,
        // and every finding it did not see would count towards resolving.
        // Left alone, its findings stay as they were.
        (_, _, false) => Part::Unusable(problems),
        (true, _, true) => Part::Runs,
        (false, false, true) => Part::LeftOut,
    }
}

/// Run the checks over a world that is already loaded. Pure apart from the
/// metric and log queries the checks make themselves.
fn run_checks(world: &World, settings: &Settings, only: &[String]) -> Vec<db::Outcome> {
    catalogue::CHECKS
        .iter()
        .filter(|check| matches!(part_of(check, settings, only), Part::Runs))
        .map(|check| {
            let mut report = CheckReport::new(check.id);
            (check.run)(world, settings, &mut report);
            checks::ports_gone(world, &mut report);
            let found = report
                .findings
                .iter()
                .filter_map(|finding| {
                    let data = world.device(&finding.device_id)?;
                    let mut finding = finding.clone();
                    if data.syntax != nocturne_drivers::hier::Syntax::Ios {
                        say_nothing_in_ios(&mut finding);
                    }
                    Some(to_insight(
                        &finding,
                        check.category,
                        finding.severity.unwrap_or(check.severity),
                        data.name(),
                        data.lab(),
                        world.now,
                    ))
                })
                .collect();
            db::Outcome {
                check: check.id,
                found,
                evaluated: report.evaluated().clone(),
                skipped: owned(report.skips()),
                nothing: owned(report.nothings()),
                judged: report.judged_ids().clone(),
                proven: report.proven_ids().clone(),
                undecided: report.undecided_ids().clone(),
                standing: report.standing_ids().clone(),
                over: report.over_ids().clone(),
                missing: report.missing_ids().clone(),
            }
        })
        .collect()
}

fn owned<'a>(
    reasons: impl Iterator<Item = (&'a str, &'static str)>,
) -> BTreeMap<String, &'static str> {
    reasons
        .map(|(device_id, reason)| (device_id.to_string(), reason))
        .collect()
}

/// The commands and lines the checks write are in the grammar of IOS and its
/// relatives. On any other device they are not a suggestion but a riddle, and
/// as the lines of a change they would be refused or, worse, mean something.
fn say_nothing_in_ios(finding: &mut Finding) {
    if let Some(suggestion) = finding.suggestion.as_mut() {
        suggestion.commands = None;
        suggestion.config_lines = None;
    }
}

/// The coverage of what every check has said about every device. A check that
/// did not run in this scan keeps what it said when it did; its row says why
/// only where it has said nothing — switched off if it is, and never that it
/// is switched off when it is not.
fn coverage_of(
    world: &World,
    settings: &Settings,
    only: &[String],
    examined: &Examined,
    previous: Option<&Coverage>,
    whole: bool,
) -> Coverage {
    let mut oldest_at: Option<i64> = None;
    let checks: Vec<CheckCoverage> = catalogue::CHECKS
        .iter()
        .map(|check| {
            let part = part_of(check, settings, only);
            match &part {
                Part::SwitchedOff => {
                    let reasons = vec![SWITCHED_OFF.into()];
                    return not_run(check, world.devices.len(), world.now, false, reasons);
                }
                Part::Unusable(problems) => return could_not_run(check, world, problems),
                Part::Runs | Part::LeftOut => {}
            }
            let Some(said) = examined.checks.get(check.id) else {
                return last_said(check, previous).unwrap_or_else(|| {
                    not_run(
                        check,
                        world.devices.len(),
                        world.now,
                        true,
                        vec!["not part of this scan, which was limited to other checks".into()],
                    )
                });
            };
            oldest_at = Some(oldest_at.map_or(said.oldest, |at| at.min(said.oldest)));
            let mut reasons: Vec<Reason> = said
                .reasons
                .iter()
                .map(|(reason, devices)| Reason {
                    reason: reason.clone(),
                    devices: *devices,
                })
                .collect();
            let mut skipped: usize = reasons.iter().map(|reason| reason.devices).sum();
            let asked = said.evaluated + skipped;
            if let Some(never) = world.devices.len().checked_sub(asked).filter(|n| *n > 0) {
                skipped += never;
                reasons.push(Reason {
                    reason: "no scan has looked at the device yet".into(),
                    devices: never,
                });
                reasons.sort_by_key(|reason| std::cmp::Reverse(reason.devices));
            }
            CheckCoverage {
                check: check.id.to_string(),
                title: check.title.to_string(),
                category: check.category,
                enabled: true,
                evaluated: said.evaluated,
                skipped,
                findings: examined.findings.get(check.id).copied().unwrap_or(0),
                reasons,
                scanned_at: said.newest,
            }
        })
        .collect();

    // From every row, kept ones too: what was missing when a check last ran
    // is still the reason its row says what it says.
    let missing: BTreeSet<String> = checks
        .iter()
        .flat_map(|row| {
            row.reasons
                .iter()
                .filter(|reason| reason.reason.contains("feature is not installed"))
                .map(move |reason| format!("{}: {}", row.check, reason.reason))
        })
        .collect();
    Coverage {
        scanned_at: world.now,
        devices: world.devices.len(),
        scanned: world.target_count(),
        full_at: if whole {
            Some(world.now)
        } else {
            previous.and_then(|previous| previous.full_at)
        },
        oldest_at,
        link_source: world.link_source.to_string(),
        links: world.links.len(),
        checks,
        missing_sources: missing.into_iter().collect(),
        // Set by the caller, which knows when the scan started.
        took_ms: 0,
        settings_problems: settings.problems.clone(),
    }
}

/// Everything a scan needs that only another feature can answer.
struct FromOtherFeatures {
    topology: Option<Value>,
    applied_changes: Option<HashMap<String, Vec<AppliedChange>>>,
    backups: Option<HashMap<String, i64>>,
    saved: Option<HashMap<String, Saved>>,
    qos: Option<HashMap<String, QosRead>>,
}

async fn ask_other_features(app: &App, device_ids: &[String]) -> FromOtherFeatures {
    let methods = app.methods();
    let topology = if methods.contains(&"topology.get") {
        // The filter is said to be empty rather than left out, or the default
        // view's would apply, and a map somebody narrowed to one lab would
        // take the links of the real network away from the checks.
        app.rpc("topology.get", json!({"layer": "physical", "filter": {}}))
            .await
            .ok()
    } else {
        None
    };
    let applied_changes = if methods.contains(&"changes.list") {
        // The feature is there but could not answer: treat its data as absent
        // rather than as "no change was applied".
        applied_changes(app).await.ok()
    } else {
        None
    };
    let (backups, saved) = if methods.contains(&"config.devices") {
        (
            backups(app).await.ok(),
            whether_saved(app, device_ids).await.ok(),
        )
    } else {
        (None, None)
    };
    let qos = if methods.contains(&"monitor.qos") {
        classes(app).await.ok()
    } else {
        None
    };
    FromOtherFeatures {
        topology,
        applied_changes,
        backups,
        saved,
        qos,
    }
}

/// When each running configuration was last read. The store knows when a text
/// was *new*, and calls a configuration nobody changed for a month a month
/// old, however many backups found it unchanged.
async fn backups(app: &App) -> AppResult<HashMap<String, i64>> {
    let answer = app.rpc("config.devices", json!({})).await?;
    Ok(rows(&answer)
        .iter()
        .filter_map(|row| {
            Some((
                row["device_id"].as_str()?.to_string(),
                row["running"]["fetched_at"].as_i64()?,
            ))
        })
        .collect())
}

/// Whether the last backup of each device found it saved. Only the
/// configuration feature knows which two versions one backup read, and only
/// those two can be compared.
async fn whether_saved(app: &App, device_ids: &[String]) -> AppResult<HashMap<String, Saved>> {
    let everybody = device_ids.is_empty();
    let asked: Vec<String> = if everybody {
        inventory::list(app, &Default::default())?
            .into_iter()
            .map(|row| row.device.id)
            .collect()
    } else {
        device_ids.to_vec()
    };
    let answer = app
        .rpc(
            "config.unsaved",
            json!({"device_ids": (!everybody).then_some(&asked)}),
        )
        .await?;
    // Those that are saved are only counted in the answer: they are the ones
    // it names nowhere else.
    let mut saved: HashMap<String, Saved> = asked.into_iter().map(|id| (id, Saved::Yes)).collect();
    for row in rows(&answer["not_comparable"]) {
        if let Some(device_id) = row["device_id"].as_str() {
            saved.insert(device_id.to_string(), Saved::NoPair);
        }
    }
    for row in rows(&answer["devices"]) {
        if let (Some(device_id), Some(running), Some(startup)) = (
            row["device_id"].as_str(),
            row["running_version_id"].as_i64(),
            row["startup_version_id"].as_i64(),
        ) {
            saved.insert(
                device_id.to_string(),
                Saved::No {
                    running,
                    startup,
                    read_at: row["fetched_at"].as_i64().unwrap_or_default(),
                },
            );
        }
    }
    Ok(saved)
}

/// The classes each device has, for those whose last QoS read worked: what is
/// missing there is missing from the device. Read to the end, or a class on
/// the last page would be taken for one that is gone.
async fn classes(app: &App) -> AppResult<HashMap<String, QosRead>> {
    let mut reads: HashMap<String, QosRead> = HashMap::new();
    let mut cursor = Value::Null;
    for _ in 0..QOS_PAGES {
        let params = json!({"limit": QOS_PAGE, "cursor": cursor});
        let answer = app.rpc("monitor.qos", params).await?;
        for device in rows(&answer["coverage"]["devices"]) {
            // A read that worked and could not place a class says so, and then
            // what is missing from the rows may be that one.
            if !device["error"].is_null() {
                continue;
            }
            if let (Some("ok"), Some(device_id), Some(at)) = (
                device["state"].as_str(),
                device["device_id"].as_str(),
                device["at"].as_i64(),
            ) {
                reads.entry(device_id.to_string()).or_default().at = at;
            }
        }
        for row in rows(&answer["rows"]) {
            let Some(read) = row["device_id"].as_str().and_then(|id| reads.get_mut(id)) else {
                continue;
            };
            let text = |key: &str| row[key].as_str().unwrap_or_default();
            // A class without a series of its own (too many on the device, or
            // two of one name) is there all the same.
            read.classes.insert(row["instance"].as_str().map_or_else(
                || {
                    format!(
                        "{}|{}|{}/{}",
                        text("interface"),
                        text("direction"),
                        text("policy"),
                        text("class")
                    )
                },
                str::to_string,
            ));
        }
        cursor = answer["next_cursor"].clone();
        if cursor.is_null() {
            return Ok(reads);
        }
    }
    Err(AppError::internal(
        "`monitor.qos` kept answering with another page, so it was not read to the end",
    ))
}

fn rows(answer: &Value) -> &[Value] {
    answer.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The changes that were applied, by device.
///
/// Read to the end: a change that is missing here is a change somebody made
/// "outside Nocturne". With the newest page alone, a lab somebody practises in
/// pushed out what had been applied to a real switch that morning.
async fn applied_changes(app: &App) -> AppResult<HashMap<String, Vec<AppliedChange>>> {
    let mut per_device: HashMap<String, Vec<AppliedChange>> = HashMap::new();
    let mut cursor = Value::Null;
    for _ in 0..CHANGES_PAGES {
        let params = json!({"state": "applied", "limit": CHANGES_PAGE, "cursor": cursor});
        let answer = app.rpc("changes.list", params).await?;
        let page = answer.as_array().map(Vec::as_slice).unwrap_or_default();
        for change in page {
            let applied = AppliedChange {
                id: change["id"].as_str().unwrap_or_default().to_string(),
                title: change["title"].as_str().unwrap_or_default().to_string(),
                at: change["updated_at"].as_i64().unwrap_or_default(),
            };
            let devices = change["devices"].as_array().map(Vec::as_slice);
            for device in devices.unwrap_or_default() {
                if let Some(device_id) = device["device_id"].as_str() {
                    per_device
                        .entry(device_id.to_string())
                        .or_default()
                        .push(applied.clone());
                }
            }
        }
        match page.last() {
            Some(last) if page.len() >= CHANGES_PAGE => cursor = last["id"].clone(),
            _ => return Ok(per_device),
        }
    }
    Err(AppError::internal(
        "`changes.list` kept answering with full pages, so it was not read to the end",
    ))
}

/// Run a scan. `device_ids` empty = every device; `checks` empty = every
/// enabled check.
pub async fn run(app: &App, device_ids: Vec<String>, checks: Vec<String>) -> AppResult<Summary> {
    for check in &checks {
        if catalogue::get(check).is_none() {
            return Err(AppError::invalid(format!(
                "there is no check called `{check}`; `insights.checks` lists them"
            )));
        }
    }
    let state = app.state::<ScanState>();
    let _serialised = state.running.lock().await;
    let settings = settings::load(app)?;
    // Before anything of this scan is written: what is open now has had its
    // alert, and what this scan opens has not.
    alerts::take_over(app).await?;
    // What is new about a device can end a finding another one owns.
    let mut device_ids = device_ids;
    if !device_ids.is_empty() {
        device_ids.extend(db::owners_of_shared(app.store(), &device_ids)?);
    }
    let external = ask_other_features(app, &device_ids).await;
    // Read under the lock, so it is the coverage of the scan before this one.
    let previous = last_coverage(app).ok().flatten();

    let app_for_scan = app.clone();
    let for_scan = settings.clone();
    let worker = tokio::task::spawn_blocking(move || {
        let settings = for_scan;
        let started = std::time::Instant::now();
        let now = nocturne_app::util::now_ms();
        let store = app_for_scan.store();
        let inventory: BTreeSet<String> = inventory::list(&app_for_scan, &Default::default())?
            .into_iter()
            .map(|row| row.device.id)
            .collect();
        db::forget_missing(store, &inventory, now)?;
        end_switched_off(&app_for_scan, &settings, now - BY_HAND_MS, now)?;
        let mut world = world::load(
            &app_for_scan,
            LoadRequest {
                device_ids: &device_ids,
                include_lab: settings.include_lab,
                links: Vec::new(),
                link_source: "none",
                applied_changes: external.applied_changes,
                backups: external.backups,
                saved: external.saved,
                qos: external.qos,
                now,
            },
        )?;
        match external.topology.as_ref() {
            Some(graph) => {
                world.links = links::from_topology(graph, &world.devices);
                world.link_source = "topology";
            }
            None => {
                world.links = links::from_neighbors(&world.devices);
                world.link_source = "neighbors";
            }
        }
        let outcomes = run_checks(&world, &settings, &checks);
        // Timed before the findings are stored rather than after, because the
        // coverage goes into the same transaction as them: the two must agree,
        // and `took_ms` missing the cost of its own write is a far smaller
        // inaccuracy than a reader seeing findings from a scan that, according
        // to the coverage, never happened.
        let took_ms = started.elapsed().as_millis() as u64;
        let targets: BTreeSet<String> = world.targets().map(|data| data.id().to_string()).collect();
        let known: BTreeSet<String> = world
            .devices
            .iter()
            .map(|data| data.id().to_string())
            .collect();
        let read_at = readings::of(&world);
        let void: Vec<&'static str> = catalogue::CHECKS
            .iter()
            .filter(|check| {
                matches!(
                    part_of(check, &settings, &checks),
                    Part::SwitchedOff | Part::Unusable(_)
                )
            })
            .map(|check| check.id)
            .collect();
        let whole = device_ids.is_empty() && checks.is_empty();
        let (changed, coverage) = db::reconcile(
            store,
            &db::Scan {
                now,
                targets: &targets,
                known: &known,
                read_at: &read_at,
                outcomes: &outcomes,
                void: &void,
            },
            |examined| Coverage {
                took_ms,
                ..coverage_of(
                    &world,
                    &settings,
                    &checks,
                    examined,
                    previous.as_ref(),
                    whole,
                )
            },
        )?;
        let findings: usize = outcomes.iter().map(|outcome| outcome.found.len()).sum();
        Ok::<_, AppError>((
            now,
            changed,
            coverage,
            findings,
            outcomes.len(),
            device_ids,
            read_at,
        ))
    });
    let (now, changed, coverage, findings, checks_run, device_ids, read_at) = worker
        .await
        .map_err(|err| AppError::internal(format!("the scan did not finish: {err}")))??;

    // Already stored, with the findings, in one transaction. This only puts
    // it where `coverage()` looks first.
    let coverage = Arc::new(coverage);
    *state.last_coverage.lock() = Some(coverage.clone());

    let summary = Summary {
        devices: coverage.scanned,
        opened: changed.opened.len(),
        resolved: changed.resolved.len(),
        open: changed.open.len(),
        findings,
        checks_run,
        took_ms: coverage.took_ms,
        settings_problems: coverage.settings_problems.clone(),
    };
    app.publish(
        "insights.changed",
        &json!({
            "device_id": (device_ids.len() == 1).then(|| device_ids[0].clone()),
            "opened": changed.opened.len(),
            "resolved": changed.resolved.len(),
        }),
    );
    alerts::settle(app, After::Scan(now, &read_at)).await;
    Ok(summary)
}

/// End what the checks that are switched off have open, if it was last seen
/// before `seen_before`.
fn end_switched_off(
    app: &App,
    settings: &Settings,
    seen_before: i64,
    now: i64,
) -> AppResult<usize> {
    let off: Vec<&'static str> = catalogue::CHECKS
        .iter()
        .filter(|check| settings.switch_readable(check.id) && !settings.enabled(check.id))
        .map(|check| check.id)
        .collect();
    db::end_switched_off(app.store(), &off, seen_before, now)
}

/// Somebody changed the settings of this feature. What they say about the
/// findings there are is done now: waiting for the next scan would leave an
/// alert ringing about a check that was switched off to silence it.
async fn settings_changed(app: &App) -> AppResult<()> {
    {
        let state = app.state::<ScanState>();
        // A scan in progress works by the settings it started with.
        let _serialised = state.running.lock().await;
        let settings = settings::load(app)?;
        let now = nocturne_app::util::now_ms();
        let ended = end_switched_off(app, &settings, i64::MAX, now)?;
        let marked = mark_switched_off(app, &settings, now)?;
        if ended > 0 || marked {
            app.publish(
                "insights.changed",
                &json!({"device_id": null, "opened": 0, "resolved": ended}),
            );
        }
    }
    alerts::settle(app, After::Decision).await;
    Ok(())
}

/// Devices left the inventory. Returns those whose findings they shared.
async fn devices_deleted(app: &App, ids: &[&str]) -> AppResult<Vec<String>> {
    let mut shared = BTreeSet::new();
    {
        let state = app.state::<ScanState>();
        // A scan in progress would write back what is taken out here.
        let _serialised = state.running.lock().await;
        let now = nocturne_app::util::now_ms();
        for id in ids {
            shared.extend(db::forget_device(app.store(), id, now)?);
        }
        for id in ids {
            shared.remove(*id);
        }
    }
    app.publish(
        "insights.changed",
        &json!({"device_id": null, "opened": 0, "resolved": shared.len()}),
    );
    alerts::settle(app, After::Decision).await;
    Ok(shared.into_iter().collect())
}

/// `insights.scan` runs as a job: a full scan reads every device's collected
/// data and the UI should be able to watch it.
pub fn start_job(app: &App, device_ids: Vec<String>, checks: Vec<String>) -> AppResult<Value> {
    let title = match device_ids.len() {
        0 => "Scan every device for issues".to_string(),
        1 => format!(
            "Scan {} for issues",
            inventory::get(app, &device_ids[0])
                .map(|device| device.name)
                .unwrap_or_else(|_| device_ids[0].clone())
        ),
        count => format!("Scan {count} devices for issues"),
    };
    let spec = jobs::JobSpec::new("insights.scan", title)
        .devices(&device_ids)
        .origin("user");
    let job = jobs::start(app, spec, move |ctx| async move {
        let summary = run(ctx.app(), device_ids, checks).await?;
        for problem in &summary.settings_problems {
            ctx.warn(format!(
                "a setting could not be used, so the checks that read it did not run: {}",
                problem.message
            ));
        }
        ctx.info(format!(
            "{} over {}: {} new, {} over",
            words::count(summary.findings, "finding"),
            words::count(summary.devices, "device"),
            summary.opened,
            summary.resolved
        ));
        Ok(serde_json::to_value(summary)?)
    });
    Ok(jobs::started(&job))
}

/// Scan automatically after collections and configuration changes, debounced.
pub fn spawn_watcher(app: &App) {
    app.spawn("insights.watcher", watcher(app.clone()));
}

/// What the next automatic scan is about, and when it is due.
#[derive(Debug, Default)]
struct Waiting {
    devices: BTreeSet<String>,
    /// Something happened that cannot be attributed to one device: the scan
    /// then covers everything.
    everything: bool,
    /// When the first and the last of the events it waits for came.
    since: Option<(Instant, Instant)>,
}

impl Waiting {
    fn add(&mut self, now: Instant, device_id: Option<&str>) {
        match device_id {
            Some(device_id) => {
                self.devices.insert(device_id.to_string());
            }
            None => self.everything = true,
        }
        self.since = Some((self.since.map_or(now, |(first, _)| first), now));
    }

    /// One delay after the last event, and no later than the first event's
    /// patience: on a network that is polled all the time there is always
    /// another event, and a deadline that each one moves never comes.
    fn due(&self, delay: Duration) -> Option<Instant> {
        let (first, last) = self.since?;
        let patience = (delay * PATIENCE).min(PATIENCE_MAX).max(delay);
        Some((last + delay).min(first + patience))
    }

    fn take(&mut self) -> Waiting {
        std::mem::take(self)
    }
}

async fn watcher(app: App) {
    let mut events = app.subscribe();
    let shutdown = app.shutdown_token();
    let mut waiting = Waiting::default();
    // At the start and not only at the first scan: what somebody dismisses,
    // opens again or sets before that is compared with this list too.
    if let Err(err) = alerts::take_over(&app).await {
        tracing::warn!(error = %err.message, "the alerts of an earlier version could not be taken over yet");
    }

    loop {
        let settings = settings::load(&app).ok();
        let delay = settings
            .as_ref()
            .map_or(5_000, |settings| settings.auto_scan_delay_ms);
        // Settings that cannot be read at all are no permission to scan.
        let auto_scan = settings.is_some_and(|settings| settings.auto_scan);
        let due = waiting.due(Duration::from_millis(delay));
        let wait = async {
            match due {
                Some(due) => tokio::time::sleep_until(due).await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::select! {
            // In this order: with events always ready, a fair choice would
            // put the scan off by chance, as the deadline used to for sure.
            biased;
            _ = shutdown.cancelled() => break,
            _ = wait => {
                let batch = waiting.take();
                // Until one scan has covered everything there are devices
                // nobody has looked at, and no event need ever name them.
                let first = last_coverage(&app)
                    .ok()
                    .flatten()
                    .is_none_or(|coverage| coverage.full_at.is_none());
                let devices: Vec<String> = if batch.everything || first {
                    Vec::new()
                } else {
                    batch.devices.iter().cloned().collect()
                };
                if let Err(err) = run(&app, devices, Vec::new()).await {
                    tracing::warn!(error = %err.message, "the automatic scan failed");
                    // What it was about has still not been looked at.
                    waiting.everything |= batch.everything;
                    waiting.devices.extend(batch.devices);
                }
            }
            event = events.recv() => {
                let event = match event {
                    Ok(event) => event,
                    // Lagged: events were missed, so the next scan should be
                    // over everything rather than over nothing — and a
                    // decision may have been among them.
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        if auto_scan {
                            waiting.add(Instant::now(), None);
                        } else {
                            alerts::settle(&app, After::Decision).await;
                        }
                        continue;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                };
                match event.topic.as_str() {
                    "collect.updated" | "config.changed" | "logs.signal" if auto_scan => {
                        waiting.add(Instant::now(), event.payload["device_id"].as_str());
                    }
                    "settings.changed" if event.payload["section"] == settings::SECTION => {
                        if let Err(err) = settings_changed(&app).await {
                            tracing::warn!(error = %err.message, "the findings could not be brought in line with the settings");
                        }
                    }
                    "devices.changed" if event.payload["change"] == "deleted" => {
                        let ids: Vec<&str> = rows(&event.payload["ids"])
                            .iter()
                            .filter_map(Value::as_str)
                            .collect();
                        for id in &ids {
                            waiting.devices.remove(*id);
                        }
                        match devices_deleted(&app, &ids).await {
                            Ok(shared) if auto_scan => {
                                for id in &shared {
                                    waiting.add(Instant::now(), Some(id));
                                }
                            }
                            Ok(_) => {}
                            Err(err) => tracing::warn!(error = %err.message, "the findings of a deleted device could not be removed"),
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// What the scans have covered, with the findings there are now: one that
/// ended with its check or left with its device since the last scan would
/// otherwise still be counted beside a list without it.
pub fn coverage(app: &App) -> AppResult<Option<Coverage>> {
    let Some(mut coverage) = last_coverage(app)? else {
        return Ok(None);
    };
    let findings = db::findings_by_check(app.store())?;
    for row in &mut coverage.checks {
        row.findings = findings.get(&row.check).copied().unwrap_or(0);
    }
    Ok(Some(coverage))
}

/// Checks that were switched off say so from then on, and not from the next
/// scan: with their findings ended, the row would read as clear until then.
fn mark_switched_off(app: &App, settings: &Settings, now: i64) -> AppResult<bool> {
    let Some(mut coverage) = last_coverage(app)? else {
        return Ok(false);
    };
    let devices = coverage.devices;
    let mut marked = false;
    for check in catalogue::CHECKS {
        if !matches!(part_of(check, settings, &[]), Part::SwitchedOff) {
            continue;
        }
        let row = coverage.checks.iter_mut().find(|row| row.check == check.id);
        if let Some(row) = row.filter(|row| row.enabled) {
            *row = not_run(check, devices, now, false, vec![SWITCHED_OFF.into()]);
            marked = true;
        }
    }
    if marked {
        app.store().kv_set("insights.coverage", &coverage)?;
        *app.state::<ScanState>().last_coverage.lock() = Some(Arc::new(coverage));
    }
    Ok(marked)
}

/// The coverage of the last scan, from memory or from the store.
fn last_coverage(app: &App) -> AppResult<Option<Coverage>> {
    if let Some(coverage) = app.state::<ScanState>().last_coverage.lock().clone() {
        return Ok(Some((*coverage).clone()));
    }
    let stored: Option<Coverage> = app.store().kv_get("insights.coverage")?;
    Ok(stored.map(|mut coverage| {
        // Stored before rows carried their own time, every row was from the
        // scan the coverage was. Left at zero, the row would be served, and
        // kept by the next scan limited to other checks, as run in 1970.
        for row in &mut coverage.checks {
            if row.scanned_at == 0 {
                row.scanned_at = coverage.scanned_at;
            }
        }
        coverage
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With clocks that are numbers: the integration test shows that the
    /// watcher does it, and this one shows when.
    #[test]
    fn a_scan_waits_for_a_pause_but_not_for_longer_than_its_patience() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let delay = Duration::from_millis(5_000);
        let due = |events: &[u64], delay: Duration| {
            let mut waiting = Waiting::default();
            for ms in events {
                waiting.add(at(*ms), Some("a"));
            }
            waiting.due(delay).map(|due| due - start)
        };
        assert_eq!(due(&[], delay), None, "nothing to scan for");
        assert_eq!(due(&[0], delay), Some(Duration::from_secs(5)));
        assert_eq!(
            due(&[0, 3_000], delay),
            Some(Duration::from_secs(8)),
            "a burst is one scan"
        );
        let stream: Vec<u64> = (0..600).map(|second| second * 1_000).collect();
        assert_eq!(due(&stream, delay), Some(Duration::from_secs(60)));
        // Short delays have a short patience, and a delay longer than a
        // minute is what somebody asked for.
        let short = Duration::from_millis(50);
        assert_eq!(due(&stream, short), Some(Duration::from_millis(600)));
        let long = Duration::from_secs(300);
        assert_eq!(due(&stream, long), Some(long));
    }

    #[test]
    fn an_event_without_a_device_makes_the_next_scan_one_of_everything() {
        let mut waiting = Waiting::default();
        waiting.add(Instant::now(), Some("a"));
        waiting.add(Instant::now(), None);
        let batch = waiting.take();
        assert!(batch.everything && batch.devices.contains("a"));
        assert!(!waiting.everything && waiting.devices.is_empty() && waiting.since.is_none());
    }
}
