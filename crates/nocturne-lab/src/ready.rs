//! Getting a lab's devices ready to work with: each is logged in to, read
//! whole and backed up once, so that nobody opens a copied or a designed
//! network and finds devices Nocturne knows nothing about.
//!
//! A copy logs in with the credential of the device it was made from. Where
//! that does not work (the simulator does not know every form a device stores
//! a password in, and the line with it may be one it refused), nobody could
//! work with the copy: its console is opened instead, and whoever asked is
//! told so, with the reason and the lines.

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;

use nocturne_app::collect::{self, ProblemCode};
use nocturne_app::connect::{self, Cli, CliOptions};
use nocturne_app::jobs::{self, Job, JobCtx, JobSpec, JobState};
use nocturne_app::model::Device;
use nocturne_app::{App, AppError, AppResult};
use nocturne_drivers::model::Kind;
use nocturne_drivers::session::Mode;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::model::{self, LabRecord};
use crate::runtime::{self, RunningLab};
use crate::{devices, words};

/// What opens the console of a copy whose login does not work.
pub const OPEN_CONSOLE: [&str; 3] = ["line con 0", "no login", "privilege level 15"];

/// Devices worked on at a time.
const AT_ONCE: usize = 4;

/// One lab device to get ready.
#[derive(Clone, Debug)]
pub struct Target {
    pub node: String,
    pub device_id: String,
    /// It has a configuration: a router or a switch, not a PC.
    pub network: bool,
    /// It keeps VLANs and a table of MAC addresses.
    pub switch: bool,
}

/// The devices of a lab, in the order of its nodes.
pub fn targets(app: &App, record: &LabRecord) -> AppResult<Vec<Target>> {
    let mut ids = devices::device_ids(app, &record.id)?;
    Ok(record
        .spec
        .nodes
        .iter()
        .filter_map(|node| {
            let (profile, _) = devices::node_profile(&node.model)?;
            Some(Target {
                device_id: ids.remove(&node.name)?,
                node: node.name.clone(),
                network: profile == devices::NETWORK_PROFILE,
                switch: devices::is_switch(&node.model),
            })
        })
        .collect())
}

/// What came of reading one device.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Reading {
    pub node: String,
    pub device_id: String,
    /// What the device said to the login it was given, when its console had
    /// to be opened because of it.
    pub opened: Option<String>,
    /// What it has and could not be read, each with the reason.
    pub problems: Vec<String>,
    /// Why nothing was read at all.
    pub error: Option<String>,
}

/// Do `work`, which signs in to the devices of a running lab, and end the job
/// when the lab is stopped or deleted. Every login of a stopped lab starts it
/// (that is how a console is opened on one), so a job that went on with the
/// rest of its devices would start the lab again under whoever stopped it.
pub async fn while_running<T>(
    ctx: &JobCtx,
    lab: &RunningLab,
    work: impl Future<Output = AppResult<T>>,
) -> AppResult<T> {
    let mut work = std::pin::pin!(work);
    tokio::select! {
        biased;
        _ = lab.cancel.cancelled() => {
            // The way a person would end it: what is under way is dropped, and
            // the backup it waits for is ended with it.
            let _ = jobs::cancel(ctx.app(), ctx.id());
            work.await
        }
        result = &mut work => result,
    }
}

/// Do `work` for every item, a few at a time, calling `told` with how many are
/// done. The results come in the order of the items; `Err` when the job was
/// cancelled, which ends what is still under way.
pub async fn each<I, T, F, Fut>(
    ctx: &JobCtx,
    items: Vec<I>,
    told: impl Fn(usize, usize),
    work: F,
) -> AppResult<Vec<T>>
where
    T: Send + 'static,
    F: Fn(App, I) -> Fut,
    Fut: Future<Output = T> + Send + 'static,
{
    let total = items.len();
    let places = Arc::new(Semaphore::new(AT_ONCE));
    let mut tasks = JoinSet::new();
    for (index, item) in items.into_iter().enumerate() {
        let places = Arc::clone(&places);
        let work = work(ctx.app().clone(), item);
        tasks.spawn(async move {
            let _place = places.acquire_owned().await;
            (index, work.await)
        });
    }
    let mut results: BTreeMap<usize, T> = BTreeMap::new();
    told(0, total);
    loop {
        // Dropping the set ends the tasks that are left.
        let next = tokio::select! {
            biased;
            _ = ctx.token().cancelled() => return Err(jobs::cancelled()),
            next = tasks.join_next() => next,
        };
        match next {
            None => return Ok(results.into_values().collect()),
            Some(Ok((index, result))) => {
                results.insert(index, result);
                told(results.len(), total);
            }
            Some(Err(err)) => {
                return Err(AppError::internal(format!(
                    "one of the devices could not be worked on: {err}"
                )));
            }
        }
    }
}

/// Log in to every device and read everything it can tell.
pub async fn read(
    ctx: &JobCtx,
    lab_id: &str,
    targets: Vec<Target>,
    told: impl Fn(usize, usize),
) -> AppResult<Vec<Reading>> {
    let lab_id = lab_id.to_string();
    each(ctx, targets, told, move |app, target| {
        let lab_id = lab_id.clone();
        async move { read_one(&app, &lab_id, target).await }
    })
    .await
}

async fn read_one(app: &App, lab_id: &str, target: Target) -> Reading {
    let mut reading = Reading {
        node: target.node.clone(),
        device_id: target.device_id.clone(),
        ..Reading::default()
    };
    let mut cli = match log_in(app, &target).await {
        Ok(cli) => cli,
        Err(Shut::Login(said)) if target.network => {
            let opened = match open_console(app, lab_id, &target.node) {
                Ok(()) => log_in(app, &target).await.map_err(Shut::into_words),
                Err(err) => Err(err.message),
            };
            match opened {
                Ok(cli) => {
                    reading.opened = Some(said);
                    cli
                }
                Err(why) => {
                    reading.error = Some(format!("{said} Its console could not be opened: {why}"));
                    return reading;
                }
            }
        }
        Err(shut) => {
            reading.error = Some(shut.into_words());
            return reading;
        }
    };
    let snapshot = collect::run_on(app, &mut cli, &[]).await;
    cli.close().await;
    match snapshot {
        Ok(snapshot) => {
            // A kind the device has no command for is no failure: it has
            // nothing of the sort. Nor is one that was read all but a detail
            // the simulated device does not print, nor that a router refuses
            // to speak of VLANs: one profile serves routers and switches.
            reading.problems = snapshot
                .problems
                .iter()
                .filter(|problem| {
                    problem.code != ProblemCode::Unsupported
                        && !snapshot.has(problem.kind)
                        && (target.switch || !matches!(problem.kind, Kind::Vlans | Kind::MacTable))
                })
                .map(|problem| format!("{}: {}", problem.kind, problem.message))
                .collect();
        }
        Err(err) => reading.error = Some(err.message),
    }
    reading
}

/// Why there is no session to work with.
enum Shut {
    /// The device was there and refused the login, or let it in without
    /// letting it see the configuration.
    Login(String),
    Other(String),
}

impl Shut {
    fn into_words(self) -> String {
        match self {
            Shut::Login(why) | Shut::Other(why) => why,
        }
    }
}

async fn log_in(app: &App, target: &Target) -> Result<Cli, Shut> {
    let mut cli = connect::cli(app, &target.device_id, CliOptions::default())
        .await
        .map_err(|err| match err.code {
            "unauthorized" => Shut::Login(err.message),
            _ => Shut::Other(err.message),
        })?;
    if target.network && cli.session().mode() == Mode::User {
        let said = cli
            .session()
            .warnings()
            .last()
            .cloned()
            .unwrap_or_else(|| "It does not show its configuration to this login.".into());
        cli.close().await;
        return Err(Shut::Login(said));
    }
    Ok(cli)
}

/// Let everybody in at a node's console, and keep it that way over a restart.
fn open_console(app: &App, lab_id: &str, node: &str) -> AppResult<()> {
    let name = node.to_string();
    let id = runtime::edit(app, lab_id, move |sim| {
        let id = sim
            .node_by_name(&name)
            .ok_or_else(|| AppError::not_found(format!("node `{name}` in this lab")))?;
        let outcome = sim
            .configure(id, &OPEN_CONSOLE.map(str::to_string))
            .map_err(model::sim_error)?;
        if let Some(refused) = outcome.lines.iter().find(|line| line.error) {
            return Err(AppError::new(
                "device_error",
                format!("it refused `{}`", refused.line),
            ));
        }
        sim.exec(id, "write memory").map_err(model::sim_error)?;
        Ok(id)
    })?;
    if let Some(lab) = runtime::running(app, lab_id) {
        lab.measure(id);
    }
    Ok(())
}

/// Back devices up the way the Backups page does, through the feature that
/// does it: called by name, and absent in a build without it. Device id → why
/// it was not backed up, for those that were not; `None` when this build has
/// no backups at all.
pub async fn back_up(
    ctx: &JobCtx,
    device_ids: &[String],
) -> AppResult<Option<BTreeMap<String, String>>> {
    let none_of_them = |why: &str| {
        Ok(Some(
            device_ids
                .iter()
                .map(|id| (id.clone(), why.to_string()))
                .collect(),
        ))
    };
    if device_ids.is_empty() {
        return Ok(Some(BTreeMap::new()));
    }
    let app = ctx.app();
    let started = match app
        .rpc("config.backup", json!({"device_ids": device_ids}))
        .await
    {
        Ok(started) => started,
        Err(err) if err.code == "unknown_method" => return Ok(None),
        Err(err) => return none_of_them(&err.message),
    };
    let job_id = started["job_id"].as_str().unwrap_or_default().to_string();
    let job = tokio::select! {
        biased;
        _ = ctx.token().cancelled() => {
            let _ = jobs::cancel(app, &job_id);
            return Err(jobs::cancelled());
        }
        job = jobs::wait(app, &job_id) => job?,
    };
    Ok(Some(not_backed_up(device_ids, &job)))
}

/// The devices a finished `config.backup` did not keep a configuration of,
/// with the reason of each. What the job says about a device counts however
/// the job ended: one that worked for none ends as failed, and still has the
/// reason of every device in its result.
fn not_backed_up(device_ids: &[String], job: &Job) -> BTreeMap<String, String> {
    let mut failed = BTreeMap::new();
    let told_of_all = match job.state {
        JobState::Succeeded => true,
        JobState::Failed => job.result.is_some(),
        _ => false,
    };
    if !told_of_all {
        // Of a device it does not name nobody knows that it was backed up.
        let why = job.error.as_deref().unwrap_or("the backup was cancelled");
        failed.extend(device_ids.iter().map(|id| (id.clone(), why.to_string())));
    }
    let result = job.result.as_ref().unwrap_or(&Value::Null);
    for (list, why) in [("failed", "error"), ("skipped", "reason")] {
        for row in result[list].as_array().into_iter().flatten() {
            if let Some(id) = row["device_id"].as_str() {
                let why = row[why].as_str().unwrap_or("no reason was given");
                failed.insert(id.to_string(), why.to_string());
            }
        }
    }
    failed
}

/// The device's name for a sentence, or the id when it is gone.
fn name_of(app: &App, device_id: &str) -> String {
    nocturne_app::inventory::get(app, device_id)
        .map(|device: Device| device.name)
        .unwrap_or_else(|_| device_id.to_string())
}

/// Read and back up every device of a lab that has just been started, when
/// that was never done ([`LabRecord::first_read`]).
pub fn first_read(app: &App, lab: &Arc<RunningLab>) {
    let record = match model::load(app, &lab.id) {
        Ok(record) if record.first_read => record,
        Ok(_) => return,
        Err(err) => {
            tracing::warn!(%err, "the devices of a started lab could not be read");
            return;
        }
    };
    let targets = match targets(app, &record) {
        Ok(targets) => targets,
        Err(err) => {
            tracing::warn!(%err, "the devices of a started lab could not be read");
            return;
        }
    };
    if targets.is_empty() {
        return;
    }
    let ids: Vec<String> = targets
        .iter()
        .map(|target| target.device_id.clone())
        .collect();
    let spec = JobSpec::new(
        "labs.first_read",
        format!(
            "Read and back up the {} of lab `{}`",
            words::count(ids.len(), "device", "devices"),
            record.name()
        ),
    )
    .devices(&ids)
    // Nobody asked for this one by itself: it comes with the lab's start.
    .origin("system");
    let lab = Arc::clone(lab);
    jobs::start(app, spec, move |ctx| async move {
        let work = read_and_back_up(&ctx, &lab.id, targets);
        let outcome = while_running(&ctx, &lab, work).await;
        // Once. When the lab or the whole application was stopped under it, or
        // not one device could be read (the vault is locked, say), the next
        // start does it; a person who cancels it does not want it.
        let stopped = ctx.app().shutdown_token().is_cancelled() || lab.cancel.is_cancelled();
        let in_vain = matches!(&outcome, Ok((_, 0)));
        if !stopped && !in_vain {
            runtime::change_record(ctx.app(), &lab.id, |record| {
                record.first_read = false;
                Ok(())
            })?;
        }
        outcome.map(|(result, _)| result)
    });
}

/// The job's result, and how many of the devices could be read.
async fn read_and_back_up(
    ctx: &JobCtx,
    lab_id: &str,
    targets: Vec<Target>,
) -> AppResult<(Value, usize)> {
    let configured: Vec<String> = targets
        .iter()
        .filter(|target| target.network)
        .map(|target| target.device_id.clone())
        .collect();
    let readings = read(ctx, lab_id, targets, |done, total| {
        ctx.progress(done as u64, format!("Reading them: {done} of {total}"));
    })
    .await?;
    for reading in &readings {
        tell(ctx, reading);
    }
    remember_opened(ctx.app(), lab_id, &readings)?;
    ctx.status("Backing them up");
    let failed = back_up(ctx, &configured).await?;
    for (id, why) in failed.iter().flatten() {
        ctx.device(
            id,
            "warn",
            format!("{} was not backed up: {why}", name_of(ctx.app(), id)),
        );
    }
    let read = readings
        .iter()
        .filter(|reading| reading.error.is_none())
        .count();
    let result = json!({
        "lab_id": lab_id,
        "read": readings,
        "backed_up": failed.as_ref().map(|failed| configured.len() - failed.len()),
    });
    Ok((result, read))
}

/// What came of reading a device, as lines of the job's log.
pub fn tell(ctx: &JobCtx, reading: &Reading) {
    let id = &reading.device_id;
    if let Some(said) = &reading.opened {
        ctx.device(
            id,
            "warn",
            format!(
                "The login of {} does not work, so its console was opened (`{}`). It had said: {said}",
                reading.node,
                OPEN_CONSOLE.join("`, `")
            ),
        );
    }
    for problem in &reading.problems {
        ctx.device(id, "warn", format!("{}: {problem}", reading.node));
    }
    if let Some(error) = &reading.error {
        ctx.device(
            id,
            "error",
            format!("{} was not read: {error}", reading.node),
        );
    }
}

/// Keep with each copy that its console was opened, and how.
pub fn remember_opened(app: &App, lab_id: &str, readings: &[Reading]) -> AppResult<()> {
    let opened: Vec<&Reading> = readings
        .iter()
        .filter(|reading| reading.opened.is_some())
        .collect();
    if opened.is_empty() {
        return Ok(());
    }
    runtime::change_record(app, lab_id, |record| {
        for reading in opened {
            if let Some(copy) = record.copies.get_mut(&reading.node) {
                copy.opened = OPEN_CONSOLE.map(str::to_string).to_vec();
            }
        }
        Ok(())
    })?;
    runtime::publish_changed(app, lab_id, "updated");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_that_failed_for_every_device_still_says_why_for_each() {
        let ids = ["core", "access", "edge"].map(String::from);
        let ended = |state, error: Option<&str>, result: Option<Value>| {
            let job = Job {
                state,
                error: error.map(str::to_string),
                result,
                ..Job::default()
            };
            let failed = not_backed_up(&ids, &job);
            ids.clone()
                .map(|id| failed.get(&id).cloned().unwrap_or_default())
        };
        let rows = json!({
            "failed": [{"device_id": "core", "error": "it did not answer"},
                       {"device_id": "access", "error": "it refused the login"}],
            "skipped": [{"device_id": "edge", "reason": "monitored only"}],
        });
        let each = [
            "it did not answer",
            "it refused the login",
            "monitored only",
        ];
        let all_failed = ended(JobState::Failed, Some("all 3 failed"), Some(rows.clone()));
        assert_eq!(all_failed, each);
        assert_eq!(ended(JobState::Succeeded, None, Some(rows)), each);

        // A device the result does not name was backed up, unless the job was
        // ended before it came to it.
        let one = json!({"failed": [{"device_id": "core", "error": "it did not answer"}]});
        assert_eq!(
            ended(JobState::Succeeded, None, Some(one.clone())),
            ["it did not answer", "", ""]
        );
        let cancelled = "the backup was cancelled";
        assert_eq!(
            ended(JobState::Cancelled, None, Some(one)),
            ["it did not answer", cancelled, cancelled]
        );
        assert_eq!(
            ended(JobState::Failed, Some("the disk is full"), None),
            ["the disk is full"; 3]
        );
    }
}
