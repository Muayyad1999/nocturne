//! Applying a change to a device, and undoing it when anything goes wrong.
//!
//! The order is the whole point, and it does not vary:
//!
//! connect → drift check → snapshot for verification → backup → arm the
//! dead-man switch → send → settle → verify → (roll back) → disarm → save →
//! final backup.
//!
//! Every step is recorded on the target's result and published as it
//! happens. A device is never left half-configured by Nocturne: a rejected
//! line, a failed check or a lost session all end in a rollback, and the
//! configuration is only ever saved to startup after a verified apply, never
//! while a guard is armed. When the rollback cannot put the device back, the
//! guard is what will: it stays armed, nothing is saved, and the result says
//! when the device reloads and what not to do until then. A guard that cannot
//! be cancelled is said the same way, whatever became of the change: a device
//! that is going to reload is never recorded as one that is done.

use std::panic::AssertUnwindSafe;
use std::time::Duration;

use futures::stream::FuturesUnordered;
use futures::{FutureExt, StreamExt};
use nocturne_app::connect::{self, Cli, CliOptions};
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::jobs::JobCtx;
use nocturne_app::util::now_ms;
use nocturne_app::{App, inventory};
use nocturne_drivers::hier::{self, Syntax};
use nocturne_drivers::profile::Platform;
use nocturne_drivers::session::DriverError;
use parking_lot::Mutex;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::time::Instant;

use crate::apart;
use crate::compare;
use crate::db;
use crate::model::{
    Change, ChangeState, ChangeSummary, Check, GuardPlan, Intent, Options, Plan, Step,
    TargetResult, TargetState,
};
use crate::redact::Hider;
use crate::settings::Settings;
use crate::typed;
use crate::verify;

/// Apply every target of a change, in order, `options.parallel` at a time.
pub async fn run(app: App, ctx: JobCtx, change_id: String) -> AppResult<Value> {
    let mut change = db::get(&app, &change_id)?;
    let mut options = change.options.clone();
    if change.undoes.is_some() {
        // An undo says it puts a device back, so it is always held to that,
        // whatever the change it undoes was asked to check. (An undo made
        // before `undo_of` saw to it can have the check switched off.)
        options.verify.config = true;
    }
    let settings = Settings::read(&app);
    let parallel = (options.parallel.max(1) as usize).min(settings.parallel_limit.max(1) as usize);

    let planned: Vec<(usize, String, Plan, Intent)> = change
        .targets
        .iter()
        .enumerate()
        .filter_map(|(index, target)| {
            target
                .plan
                .clone()
                .map(|plan| (index, target.device_id.clone(), plan, target.intent.clone()))
        })
        .collect();
    if planned.len() != change.targets.len() {
        return Err(AppError::conflict(
            "some devices in this change have no plan; plan the change again before applying it",
        ));
    }
    let started_at = now_ms();
    for target in &mut change.targets {
        target.result = Some(TargetResult {
            state: TargetState::Pending,
            // Waiting, and counted from here: a device that still reads like
            // this after a crash was sent nothing (`db::interrupted`).
            started_at,
            redacted: true,
            ..TargetResult::default()
        });
    }
    db::store(&app, &mut change)?;
    let title = change.title.clone();
    // Every device writes itself into the one record while the others are
    // under way (`Run::reached`).
    let record = Mutex::new(change);

    let mut in_flight = FuturesUnordered::new();
    let mut next = 0;
    let mut stop = false;
    let mut cancelled = false;
    loop {
        while !stop && in_flight.len() < parallel && next < planned.len() {
            if ctx.is_cancelled() {
                cancelled = true;
                stop = true;
                break;
            }
            let (index, device_id, plan, intent) = planned[next].clone();
            next += 1;
            let app = app.clone();
            let ctx = ctx.clone();
            let change_id = change_id.clone();
            let title = title.clone();
            let options = options.clone();
            let settings = settings.clone();
            let record = &record;
            in_flight.push(async move {
                let applying = apply_device(
                    &app,
                    &ctx,
                    (&change_id, &title),
                    Place { record, index },
                    &device_id,
                    &plan,
                    &intent,
                    &options,
                    &settings,
                );
                // A fault of Nocturne's own on one device must not take the
                // others down with it in the middle of theirs.
                let result = AssertUnwindSafe(applying).catch_unwind().await;
                let result = result.unwrap_or_else(|_| {
                    let mut target = record.lock().targets[index].clone();
                    db::interrupted(
                        &app,
                        &change_id,
                        &mut target,
                        "An internal error ended the apply",
                    );
                    target.result.unwrap_or_default()
                });
                (index, result)
            });
        }
        let Some((index, result)) = in_flight.next().await else {
            break;
        };
        let failed = result.state != TargetState::Applied;
        let device_id = planned[index].1.clone();
        let plan = &planned[index].2;
        // The audit trail is kept for ever and is read by more people than a
        // change is: it names the lines that were sent without the values in
        // them, and says which steps failed rather than quoting what a
        // device answered. The lines themselves are in the change.
        let hide = Hider::for_profiles(&app, std::slice::from_ref(&plan.profile));
        hide.learn_lines(&plan.commands);
        app.audit(
            "changes.apply",
            Some(&device_id),
            format!(
                "Change `{}` on `{}`: {}",
                title,
                inventory::get(&app, &device_id)
                    .map(|device| device.name)
                    .unwrap_or_else(|_| device_id.clone()),
                result.state.as_str().replace('_', " ")
            ),
            json!({
                "change_id": change_id,
                "state": result.state,
                "plan_hash": plan.plan_hash,
                "commands": hide.lines(&plan.commands),
                "failed_steps": failed_steps(&result),
                "before_version_id": result.before_version_id,
                "after_version_id": result.after_version_id,
            }),
        );
        {
            let mut change = record.lock();
            change.targets[index].result = Some(result);
            // Other devices may be in the middle of theirs, and to end here
            // would drop their sessions as they are. What could not be
            // written is written with the next result.
            if let Err(err) = db::store(&app, &mut change) {
                tracing::error!(%err, change_id, "the result on a device could not be stored yet");
            }
            app.publish("changes.changed", &db::summary(&app, &change));
        }
        if failed && options.stop_on_failure {
            stop = true;
        }
        if ctx.is_cancelled() {
            cancelled = true;
            stop = true;
        }
    }

    drop(in_flight);
    let mut change = record.into_inner();

    // Whatever was not started is skipped, and says why.
    let reason = if cancelled {
        "the change was cancelled before this device was reached"
    } else {
        "an earlier device failed and the change stops on failure"
    };
    for target in &mut change.targets {
        let pending = target
            .result
            .as_ref()
            .is_none_or(|result| result.state == TargetState::Pending);
        if pending {
            target.result = Some(TargetResult {
                state: TargetState::Skipped,
                started_at: now_ms(),
                finished_at: Some(now_ms()),
                error: Some(reason.to_string()),
                redacted: true,
                ..TargetResult::default()
            });
        }
    }

    change.state = outcome(&change);
    change.job_id = None;
    let summary = save_the_outcome(&app, &mut change).await?;
    // An undo that put devices back makes the change it undoes read as
    // rolled back on them — cancelled part way or not.
    crate::rollback::undone(&app, &change);
    // The errors were recorded with their values hidden; the job's result
    // carries them, the audit entry says only which steps failed.
    let states: Vec<Value> = change
        .targets
        .iter()
        .map(|target| {
            json!({
                "device_id": target.device_id,
                "state": target.result.as_ref().map(|result| result.state),
                "error": target.result.as_ref().and_then(|result| result.error.clone()),
            })
        })
        .collect();
    let audited: Vec<Value> = change
        .targets
        .iter()
        .map(|target| {
            json!({
                "device_id": target.device_id,
                "state": target.result.as_ref().map(|result| result.state),
                "failed_steps": target.result.as_ref().map(failed_steps).unwrap_or_default(),
            })
        })
        .collect();
    app.audit(
        "changes.apply",
        None,
        format!(
            "Applied change `{}`: {}",
            change.title,
            change.state.as_str().replace('_', " ")
        ),
        json!({"change_id": change.id, "state": change.state, "devices": audited}),
    );
    if cancelled {
        // The record is written; the job itself is reported as cancelled so
        // that nobody reads "succeeded" for something they stopped.
        return Err(nocturne_app::jobs::cancelled());
    }
    let told = json!({"change_id": change.id, "state": summary.state, "devices": states});
    end_job(&ctx, &change, told)
}

/// Write down how an apply ended. What is in hand is the only account of what
/// was done to the devices, so a store that refuses it for a moment (a disk
/// that is full, a file another program holds) is asked again before it is
/// given up.
async fn save_the_outcome(app: &App, change: &mut Change) -> AppResult<ChangeSummary> {
    for _ in 0..5 {
        match db::save(app, change) {
            Ok(summary) => return Ok(summary),
            Err(err) => {
                tracing::error!(%err, change_id = %change.id, "the outcome of a change could not be stored; trying again");
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
    db::save(app, change)
}

/// The steps of a device's result that did not go well, by name and in
/// order, each once.
fn failed_steps(result: &TargetResult) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for step in result.steps.iter().filter(|step| !step.ok) {
        if !names.contains(&step.name) {
            names.push(step.name.clone());
        }
    }
    names
}

/// The state of the change once every device has been dealt with.
pub(crate) fn outcome(change: &Change) -> ChangeState {
    let states: Vec<TargetState> = change
        .targets
        .iter()
        .map(|target| {
            target
                .result
                .as_ref()
                .map(|result| result.state)
                .unwrap_or(TargetState::Skipped)
        })
        .collect();
    let applied = states
        .iter()
        .filter(|state| **state == TargetState::Applied)
        .count();
    let undone = states
        .iter()
        .filter(|state| **state == TargetState::RolledBack)
        .count();
    let cancelled_only = states
        .iter()
        .all(|state| matches!(state, TargetState::Skipped));
    if cancelled_only {
        return ChangeState::Cancelled;
    }
    if applied == states.len() {
        return ChangeState::Applied;
    }
    // A device that kept lines of a change that did not go through has part
    // of it. Called failed, the change could be planned again, and that would
    // throw away the only record of which lines those are.
    if applied > 0 || states.contains(&TargetState::LeftAsIs) {
        return ChangeState::PartiallyApplied;
    }
    if undone
        + states
            .iter()
            .filter(|state| **state == TargetState::Skipped)
            .count()
        == states.len()
    {
        return ChangeState::RolledBack;
    }
    ChangeState::Failed
}

/// End the job in step with the change. Whoever reads the list of jobs, or
/// waits for this one, reads its state and not the change: "succeeded" for
/// one that was rolled back tells them that it is in force.
fn end_job(ctx: &JobCtx, change: &Change, result: Value) -> AppResult<Value> {
    let ended = |target: &crate::model::Target| target.result.as_ref().map(|result| result.state);
    let wrong: Vec<_> = change
        .targets
        .iter()
        .filter(|target| {
            !matches!(
                ended(target),
                Some(TargetState::Applied | TargetState::Skipped)
            )
        })
        .collect();
    let held = (change.targets.iter()).any(|target| ended(target) == Some(TargetState::Applied));
    let reason = wrong.first().filter(|_| !held).map(|first| {
        let why = first.result.as_ref().and_then(|end| end.error.as_deref());
        format!(
            "{}: {}",
            change.state.as_str().replace('_', " "),
            why.unwrap_or("no reason given")
        )
    });
    let wrong = wrong.iter().map(|target| target.device_id.clone());
    ctx.judged(wrong.collect(), reason, result)
}

// ----------------------------------------------------------------- one device

/// Records what happens on one device: steps, job log and live events.
///
/// Everything that is recorded here is kept in the change, and most of it is
/// published and logged as it happens, so it is recorded with the secret
/// values hidden (`hide`): a detail quotes the line a device rejected or the
/// lines that differ from the prediction, an error quotes what the device
/// answered, and any of those can be a key.
struct Run<'a> {
    app: &'a App,
    ctx: &'a JobCtx,
    change_id: &'a str,
    place: Place<'a>,
    device_id: String,
    device_name: String,
    result: TargetResult,
    hide: Hider,
    /// How many of the plan's lines the device took, once that is known.
    accepted: Option<usize>,
    /// The lines were waiting for a commit that did not come about.
    uncommitted: bool,
}

/// Where a device's result goes: its target in the change that is applied.
#[derive(Clone, Copy)]
struct Place<'a> {
    record: &'a Mutex<Change>,
    index: usize,
}

impl Run<'_> {
    /// Write down that from here on the device may be changed, with the
    /// version it has to get back to. It is what is left to go by when
    /// Nocturne does not live to write down how it went.
    fn reached(&self) -> AppResult<()> {
        let mut change = self.place.record.lock();
        change.targets[self.place.index].result = Some(self.result.clone());
        db::store(self.app, &mut change)
    }

    fn step(&mut self, name: &str, ok: bool, detail: impl Into<String>) {
        let detail = self.hide.text(&detail.into());
        self.result.steps.push(Step {
            name: name.to_string(),
            ok,
            detail: detail.clone(),
            at: now_ms(),
        });
        self.app.publish(
            "changes.progress",
            &json!({
                "change_id": self.change_id,
                "device_id": self.device_id,
                "step": name,
                "ok": ok,
                "detail": detail,
            }),
        );
        self.ctx.device(
            &self.device_id,
            if ok { "info" } else { "error" },
            format!("{}: {name} — {detail}", self.device_name),
        );
    }

    /// [`fires`], said of a switch this change leaves armed. Where the PC's
    /// clock was set while the change ran, what is kept of the switch is put
    /// right with the words: the next change goes by it.
    fn fires(&self, guard: &GuardPlan, armed: &Armed) -> String {
        let at = armed.at_by_the_clock_now();
        if at != armed.at
            && let Some(kept) = db::guard_on_record(self.app, &self.device_id)
        {
            db::guard_armed(
                self.app,
                &self.device_id,
                &db::ArmedGuard {
                    armed_at: at,
                    ..kept
                },
            );
        }
        fires(&self.device_name, guard, armed)
    }

    fn fail(&mut self, state: TargetState, error: impl Into<String>) {
        self.result.state = state;
        self.result.error = Some(self.hide.text(&error.into()));
        self.result.finished_at = Some(now_ms());
    }

    /// Keep the lines that were sent, each with the device's answer.
    fn sent(&mut self, lines: &[nocturne_drivers::session::CommandOutput]) {
        let hidden: Vec<_> = lines.iter().map(|line| self.hide.sent(line)).collect();
        self.result.sent.extend(hidden);
    }

    /// Keep what the device shows of itself before and after, line by line and
    /// with the values hidden. Returns whether anything is different.
    ///
    /// Worked out on the real lines: two that differ in nothing but a value
    /// are a difference, and once hidden they look the same.
    fn difference(&mut self, before: &str, after: &str) -> bool {
        let mut diff = hier::text_diff(before, after, Some(3));
        for line in &mut diff.lines {
            line.text = self.hide.line(&line.text);
        }
        let changed = diff.added + diff.removed > 0;
        self.result.difference = Some(diff);
        changed
    }

    fn done(&mut self, state: TargetState) {
        self.result.state = state;
        self.result.finished_at = Some(now_ms());
    }
}

fn sha256(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// Was the session lost, rather than the command refused?
pub(crate) fn session_lost(err: &DriverError) -> bool {
    err.ends_session()
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
async fn apply_device(
    app: &App,
    ctx: &JobCtx,
    (change_id, title): (&str, &str),
    place: Place<'_>,
    device_id: &str,
    plan: &Plan,
    intent: &Intent,
    options: &Options,
    settings: &Settings,
) -> TargetResult {
    let device = match inventory::get(app, device_id) {
        Ok(device) => device,
        Err(err) => {
            return TargetResult {
                state: TargetState::Failed,
                started_at: now_ms(),
                finished_at: Some(now_ms()),
                error: Some(Hider::for_patterns(&[]).text(&err.message)),
                redacted: true,
                ..TargetResult::default()
            };
        }
    };
    let mut run = Run {
        app,
        ctx,
        change_id,
        place,
        device_id: device_id.to_string(),
        device_name: device.name.clone(),
        result: TargetResult {
            state: TargetState::Applying,
            started_at: now_ms(),
            // Everything `Run` adds to it goes through `hide`.
            redacted: true,
            ..TargetResult::default()
        },
        // Until the session says what the device really is.
        hide: Hider::for_profiles(app, std::slice::from_ref(&device.profile)),
        accepted: None,
        uncommitted: false,
    };

    // 1. Connect.
    let mut cli = match connect::cli(
        app,
        device_id,
        CliOptions {
            wait: Duration::from_secs(settings.connect_wait_s.clamp(1, 600) as u64),
            ..CliOptions::default()
        },
    )
    .await
    {
        Ok(cli) => {
            run.step(
                "connect",
                true,
                format!("logged in to `{}`", cli.hostname()),
            );
            cli
        }
        Err(err) => {
            run.step("connect", false, err.message.clone());
            run.fail(TargetState::Failed, err.message);
            return run.result;
        }
    };
    let syntax = cli.platform.profile.config.syntax;
    let no_way_back = cli
        .platform
        .profile
        .config
        .why_not_computed()
        .map(str::to_string);
    run.hide = Hider::for_platform(&cli.platform);
    run.hide.learn_lines(&plan.commands);
    run.hide.learn_lines(&plan.rollback);
    // A plan made and approved before its device type said that nothing
    // worked out is sent to it. The approval was for lines Nocturne no longer
    // stands behind. Not a step `apply`: that one means that the device may
    // hold some of the change.
    if let (Intent::Intended { .. }, Some(why)) = (intent, &no_way_back) {
        run.fail(TargetState::Failed, format!("nothing was sent: {why}"));
        finish(&mut run, cli, settings).await;
        return run.result;
    }

    // 2. Drift check: the plan is only valid for the configuration it was made against.
    let about_apart = apart::planned(&cli.platform, plan);
    let found = match apart::read(app, &mut cli, about_apart).await {
        Ok(running) => running,
        Err(err) => {
            run.step("drift check", false, err.to_string());
            run.fail(TargetState::Failed, err.to_string());
            finish(&mut run, cli, settings).await;
            return run.result;
        }
    };
    // What the change is about and has to go back to; what is kept as a
    // version is what the device printed.
    let before = found.whole();
    let printed = found.printed;
    run.hide.learn(&before);
    if sha256(&printed) != plan.base_sha256 || found.apart != plan.apart {
        let kept_apart = cli.platform.profile.config.apart.as_ref();
        let message = match kept_apart.filter(|_| sha256(&printed) == plan.base_sha256) {
            // Planned before plans were made with what a device keeps apart:
            // undoing it would take away what it does not know was there.
            Some(spec) if plan.apart.is_none() => format!(
                "this was planned without the {} of `{}`, which its running configuration does not show — plan again, look at what is different, and approve the new plan",
                spec.what, device.name
            ),
            Some(spec) => format!(
                "the {} of `{}` changed since this was planned — plan again, look at what is different, and approve the new plan",
                spec.what, device.name
            ),
            None => format!(
                "the configuration of `{}` changed since this was planned — plan again, look at what is different, and approve the new plan",
                device.name
            ),
        };
        run.step("drift check", false, message.clone());
        // Keep what the device looks like now: that is what the operator has to look at.
        if let Ok((version, _)) = app.store().config_insert(
            device_id,
            "running",
            &printed,
            "pre-change",
            "found by a drift check before a change",
        ) {
            run.result.before_version_id = Some(version.id);
        }
        run.fail(TargetState::Failed, message);
        finish(&mut run, cli, settings).await;
        return run.result;
    }
    run.step(
        "drift check",
        true,
        "the running configuration is still the one the plan was computed against",
    );

    // A switch that an earlier change left armed since this was planned fires
    // whatever this one does, and nobody who approved this was told. A plan
    // with a switch of its own puts that in its place, as it would for one it
    // knew of.
    let left = db::guard_left(app, device_id, &printed, syntax)
        .ok()
        .flatten();
    if let Some(left) = &left
        && plan.guard.is_none()
    {
        let (earlier, switch) = (&left.armed.title, &left.armed.guard);
        let armed = format!(
            "`{earlier}` left the {} of `{}` armed: unless somebody has cancelled it since, it fires at about {} by Nocturne's clock ({})",
            switch.name,
            device.name,
            utc(left.armed.fires_at()),
            clause(&switch.effect)
        );
        if left.armed.armed_at > plan.planned_at {
            let message = format!(
                "{armed}. This change was planned before that and arms none of its own, so nothing was sent: plan again, read what the plan says of it, and approve the new plan"
            );
            run.step("drift check", false, message.clone());
            run.fail(TargetState::Failed, message);
            finish(&mut run, cli, settings).await;
            return run.result;
        }
        run.step(
            "guard",
            true,
            format!("{armed}. This change arms none of its own and does not cancel that one"),
        );
    }

    // 3. Snapshot what verification will compare against.
    let baseline = verify::snapshot(app, &mut cli, &options.verify).await;
    let wanted = options.verify.neighbors || options.verify.interfaces || options.verify.routes;
    run.step(
        "snapshot",
        baseline.notes.is_empty(),
        match (wanted, baseline.notes.is_empty()) {
            (false, _) => "nothing to read: this change checks neither neighbours, interfaces nor routes afterwards".to_string(),
            (true, true) => format!(
                "read what this change will be checked against ({})",
                [
                    options.verify.neighbors.then_some("neighbours"),
                    options.verify.interfaces.then_some("interfaces"),
                    options.verify.routes.then_some("routes"),
                ]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(", ")
            ),
            (true, false) => baseline.notes.join("; "),
        },
    );

    if let Some(why) = cli.session().ended().map(str::to_string) {
        // Nothing has been sent yet, and what cannot be read now cannot be
        // compared afterwards either.
        run.fail(
            TargetState::Failed,
            format!("nothing was sent: a read before the change ended the session ({why})"),
        );
        finish(&mut run, cli, settings).await;
        return run.result;
    }
    // A read that was given up on may still be waiting for something: a key at
    // a pager, an answer. The next line would be taken for that, and what is
    // left of it for a command. So nothing is sent before the prompt is back.
    // Asked after every snapshot, because a read the device type calls
    // optional fails without a note.
    if wanted && let Err(err) = cli.session().sync().await {
        let message = format!(
            "nothing was sent: after what was read from it, `{}` did not come back to its prompt ({err}), and a line sent now could be taken for something else",
            device.name
        );
        run.fail(TargetState::Failed, message);
        finish(&mut run, cli, settings).await;
        return run.result;
    }

    // 4. Backup, pinned so retention cannot remove what a rollback needs.
    match app.store().config_insert(
        device_id,
        "running",
        &printed,
        "pre-change",
        &format!("before change {change_id}"),
    ) {
        Ok((version, _)) => {
            run.result.before_version_id = Some(version.id);
            pin(app, version.id, change_id).await;
            run.step(
                "backup",
                true,
                format!("kept the running configuration as version {}", version.id),
            );
        }
        Err(err) => {
            run.step("backup", false, err.message.clone());
            run.fail(
                TargetState::Failed,
                format!(
                    "the change was not sent: the backup failed ({})",
                    err.message
                ),
            );
            finish(&mut run, cli, settings).await;
            return run.result;
        }
    }

    // 5. Arm the dead-man switch before anything is sent. It takes the place of
    // one an earlier change left running, and what that one was left to undo
    // is this one's to undo until this change is known to be good.
    let inherited = left
        .as_ref()
        .filter(|left| left.needed)
        .map(|left| left.armed.clone());
    // One this change does not replace still fires, whatever becomes of this.
    let other = left.map(|left| left.armed).filter(|_| plan.guard.is_none());
    // From here on the device may be changed, and a machine that loses its
    // power does not write anything down any more.
    if let Err(err) = run.reached() {
        let message = format!(
            "the change was not sent: that it is under way could not be recorded ({})",
            err.message
        );
        run.step("record", false, message.clone());
        run.fail(TargetState::Failed, message);
        finish(&mut run, cli, settings).await;
        return run.result;
    }
    let mut armed: Option<Armed> = None;
    if let Some(guard) = &plan.guard {
        let on_record = |at: i64| db::ArmedGuard {
            change_id: change_id.to_string(),
            title: title.to_string(),
            guard: guard.clone(),
            armed_at: at,
            // Where the device has to get back to: before the first of the
            // changes that are still on it.
            before_version_id: match &inherited {
                Some(earlier) => earlier.before_version_id,
                None => run.result.before_version_id,
            },
        };
        // Kept before the device hears of it: one that is armed and written
        // down nowhere reloads a device nobody expects to go away.
        let earlier = db::guard_on_record(app, device_id);
        db::guard_armed(app, device_id, &on_record(now_ms()));
        match arm(&mut cli, guard).await {
            Ok((detail, how)) => {
                db::guard_armed(app, device_id, &on_record(how.at));
                armed = Some(how);
                run.step("arm guard", true, detail);
            }
            Err(NotArmed { why, perhaps, lost }) => {
                let said = format!(
                    "nothing was sent: the {} could not be armed ({why}), and this change needs one",
                    guard.name
                );
                if perhaps {
                    let armed = Armed::now(Vec::new());
                    db::guard_armed(app, device_id, &on_record(armed.at));
                    run.step("arm guard", false, why);
                    let undo = Undo {
                        app,
                        plan,
                        before: &before,
                        about_apart,
                        settings,
                        syntax,
                        armed: Some(&armed),
                        inherited: inherited.as_ref(),
                        other: None,
                    };
                    return perhaps_armed(run, cli, &undo, said, lost).await;
                }
                match &earlier {
                    Some(earlier) => db::guard_armed(app, device_id, earlier),
                    None => db::guard_cancelled(app, device_id),
                }
                run.step("arm guard", false, why);
                run.fail(TargetState::Failed, said);
                finish(&mut run, cli, settings).await;
                return run.result;
            }
        }
    }

    let undo = Undo {
        app,
        plan,
        before: &before,
        about_apart,
        settings,
        syntax,
        armed: armed.as_ref(),
        inherited: inherited.as_ref(),
        other: other.as_ref(),
    };

    // 6. Send.
    let sent = cli.session().configure(&plan.commands).await;
    let rejected = match sent {
        Ok(result) => {
            run.sent(&result.lines);
            // Where lines wait for a commit, none of them took effect without
            // it, whatever the device said to each.
            let waits = !cli.platform.profile.config.commit.is_empty();
            run.uncommitted = waits && !result.ok();
            run.accepted = Some(match result.failed_at {
                _ if run.uncommitted => 0,
                Some(at) => at,
                None => result.lines.len(),
            });
            match (result.failed_at, result.commit_error.clone()) {
                (None, None) => {
                    run.step(
                        "apply",
                        true,
                        format!("{} commands accepted", result.lines.len()),
                    );
                    None
                }
                (failed_at, commit_error) => {
                    run.result.failed_line = failed_at;
                    let message = match (failed_at, commit_error) {
                        (Some(at), _) => format!(
                            "the device rejected `{}`: {}",
                            plan.commands.get(at).map(String::as_str).unwrap_or("?"),
                            result
                                .lines
                                .get(at)
                                .and_then(|line| line.error.clone())
                                .unwrap_or_else(|| "no reason given".into())
                        ),
                        (None, Some(error)) => format!("the device refused the change: {error}"),
                        _ => "the device refused the change".to_string(),
                    };
                    run.step("apply", false, message.clone());
                    Some(message)
                }
            }
        }
        Err(err) if session_lost(&err) => {
            run.step("apply", false, err.to_string());
            return lost(run, cli, &undo, Loss::of_the_change(err)).await;
        }
        Err(err) => {
            if matches!(err, DriverError::Untypable { .. }) {
                // Every line is looked at before the first one is typed.
                run.accepted = Some(0);
            }
            run.step("apply", false, err.to_string());
            Some(err.to_string())
        }
    };

    // 7. Settle and verify — unless the device already refused the change.
    let mut failure = rejected;
    if failure.is_none() {
        let settle = if device.lab.is_some() {
            0
        } else {
            options.verify.settle_s
        };
        if settle > 0 {
            tokio::time::sleep(Duration::from_secs(settle as u64)).await;
        }
        match apart::read(app, &mut cli, about_apart).await {
            Ok(found) => {
                let after = found.whole();
                // What the device holds now may be somebody else's doing,
                // and is as secret as what it held before.
                run.hide.learn(&after);
                let mut looked =
                    verify::Checks::new(&options.verify, plan, intent, &baseline, &before, &after);
                looked.make(app, &mut cli, &run.hide).await;
                // A check that got no answer ended its session. The change
                // itself went through, so what follows (the checks behind
                // that one, then undoing it, or disarming and saving) is done
                // in another one, and that it opens says that the change left
                // the way in. A connection that broke is a loss like any other,
                // further down.
                let mut caught_up = false;
                while cli.session().hung_up()
                    && let Some(why) = cli.session().ended().map(str::to_string)
                {
                    let by_hand = cli.platform.profile.config.why_not_computed().is_some();
                    cli = match reconnect(&mut run, cli, &undo).await {
                        Some(fresh) => fresh,
                        None => {
                            looked.give_up(&why);
                            run.result.verification = looked.found(syntax, &run.hide);
                            let story = format!(
                                "the session was lost while the change was being checked ({why})"
                            );
                            return out_of_reach(run, &undo, &story, None, by_hand);
                        }
                    };
                    // One more session for the checks, and no more: a device
                    // that hangs again would be kept waiting for each of them.
                    if caught_up || looked.is_done() {
                        looked.give_up(&why);
                        break;
                    }
                    caught_up = true;
                    looked.make(app, &mut cli, &run.hide).await;
                }
                let checks = looked.found(syntax, &run.hide);
                if plan.predicted_sha256.is_empty() {
                    run.difference(&before, &after);
                }
                let bad: Vec<String> = checks
                    .iter()
                    .filter(|check| !check.ok)
                    .map(|check| format!("{}: {}", check.name, check.detail))
                    .collect();
                run.result.verification = checks;
                // A check that could not be made does not fail the change, and
                // one reason why it could not is that the change has cut the
                // way in by now. A switch proves the way open when it is
                // cancelled; without one, ask.
                if bad.is_empty()
                    && undo.guarded().is_none()
                    && run.result.verification.iter().any(|check| check.not_run)
                    && let Err(err) = cli.session().sync().await
                {
                    run.step("verify", false, err.to_string());
                    return lost(run, cli, &undo, Loss::of_the_checks(err)).await;
                }
                if bad.is_empty() {
                    let summary = verified(&run.result.verification);
                    run.step("verify", true, summary);
                    run.result.after_version_id =
                        store_after(app, device_id, &found.printed, change_id);
                } else {
                    run.step("verify", false, bad.join(" | "));
                    failure = Some(bad.join(" | "));
                }
            }
            Err(err) if session_lost(&err) => {
                run.step("verify", false, err.to_string());
                return lost(run, cli, &undo, Loss::of_the_change(err)).await;
            }
            Err(err) => {
                run.step("verify", false, err.to_string());
                failure = Some(err.to_string());
            }
        }
    }

    // 8. Anything wrong: undo it.
    if let Some(message) = failure {
        if let Some(why) = no_way_back {
            return leave_as_is(run, cli, &undo, &why, &message).await;
        }
        return match roll_back(&mut run, &mut cli, &undo, true).await {
            Ok(()) => conclude(run, cli, &undo, message, Ok(())).await,
            Err(Unfinished::Left(left)) => conclude(run, cli, &undo, message, Err(left)).await,
            Err(Unfinished::Lost(err)) => {
                lost(run, cli, &undo, Loss::of_the_rollback(err, message)).await
            }
        };
    }

    // 9. Disarm, then save — never the other way round.
    if let Some((armed, guard)) = undo.guarded() {
        match disarm(&mut run, &mut cli, guard, armed).await {
            Ok(()) => {}
            // Until the switch is off the change has not proved that it leaves
            // the way in open, and it may be what cut the session.
            Err(StillArmed::Lost(err)) => {
                return lost(run, cli, &undo, Loss::of_the_switch(err, guard)).await;
            }
            // The reload will take the change away again, so it is not
            // recorded as applied: what is true is that the switch will fire.
            Err(StillArmed::Refused(why)) => {
                if options.save {
                    run.step(
                        "save",
                        false,
                        "not saved: the dead-man switch is still armed, and saving now would make the change survive the reload it will cause",
                    );
                }
                let fires = run.fires(guard, armed);
                run.step("guard", true, format!("left armed: it {fires}"));
                let save = by_hand(&cli.platform);
                run.fail(
                    TargetState::GuardFired,
                    format!(
                        "The change is in and passed its checks, but its {name} could not be cancelled ({why}) and is still armed: it {fires}. Nothing has been saved, so that takes the change away again. To keep the change, cancel the {name} by hand ({}) and then save the configuration{save}.",
                        cancelling(guard),
                        name = guard.name,
                    ),
                );
                finish(&mut run, cli, settings).await;
                return run.result;
            }
        }
    }
    let mut unsaved = None;
    if options.save && cli.platform.profile.config.nothing_to_save() {
        run.step(
            "save",
            true,
            "nothing to save: this device type keeps what it accepted by itself",
        );
    } else if options.save {
        let refused = match cli.session().save().await {
            Ok(outputs) => outputs
                .iter()
                .find_map(|output| output.error.clone())
                .map(|error| (error, false)),
            Err(err) => Some((err.to_string(), session_lost(&err))),
        };
        match refused {
            None => run.step("save", true, "written to the startup configuration"),
            Some((why, lost)) => {
                let save = by_hand(&cli.platform);
                unsaved = Some(if lost {
                    format!(
                        "The change is in and passed its checks, but the session was lost while it was being saved ({why}): whether it is saved is not known. Until it is, `{}` loses it when it restarts: save the configuration by hand{save}.",
                        device.name
                    )
                } else {
                    format!(
                        "The change is in and passed its checks, but it could not be saved ({why}): `{}` loses it when it restarts. Save the configuration by hand{save}.",
                        device.name
                    )
                });
                run.step("save", false, why);
            }
        }
    }
    match run.result.after_version_id {
        Some(id) => run.step(
            "final backup",
            true,
            format!("kept the configuration after the change as version {id}"),
        ),
        None => run.step(
            "final backup",
            false,
            "the configuration after the change could not be stored",
        ),
    }
    run.done(TargetState::Applied);
    // Applied it is, and there is something left for a person to do.
    run.result.error = unsaved.map(|text| run.hide.text(&text));
    finish(&mut run, cli, settings).await;
    run.result
}

/// The commands that save a configuration, to go in brackets after a sentence
/// that asks a person to do it.
fn by_hand(platform: &Platform) -> String {
    quoted(&platform.profile.config.save)
        .map(|save| format!(" ({save})"))
        .unwrap_or_default()
}

/// What a verify step that stopped nothing says. A check that could not be
/// made is named apart, so the step never reads as more checks passing than
/// were made.
fn verified(checks: &[Check]) -> String {
    let passed = checks.iter().filter(|check| !check.not_run).count();
    // That the configuration was not held against a prediction is said in
    // full: it is the one check people take for granted.
    let (unpredicted, not_run): (Vec<&Check>, Vec<&Check>) = checks
        .iter()
        .filter(|check| check.not_run)
        .partition(|check| check.name == verify::CONFIGURATION);
    let mut said = match passed {
        1 => "1 check passed".to_string(),
        _ => format!("{passed} checks passed"),
    };
    if !not_run.is_empty() {
        let names: Vec<&str> = not_run.iter().map(|check| check.name.as_str()).collect();
        said.push_str(&format!("; not run: {}", names.join(", ")));
    }
    if !unpredicted.is_empty() {
        said.push_str("; the configuration was not checked against a prediction");
    }
    said
}

/// Keep the configuration as it is after a verified change.
fn store_after(app: &App, device_id: &str, after: &str, change_id: &str) -> Option<i64> {
    match app.store().config_insert(
        device_id,
        "running",
        after,
        "post-change",
        &format!("after change {change_id}"),
    ) {
        Ok((version, _)) => Some(version.id),
        Err(err) => {
            tracing::warn!(%err, device_id, "the post-change backup could not be stored");
            None
        }
    }
}

/// Ask the configuration feature to keep this version, if it is in the build.
async fn pin(app: &App, version_id: i64, change_id: &str) {
    let _ = app
        .rpc(
            "config.pin",
            json!({"version_id": version_id, "reason": format!("needed to roll back change {change_id}")}),
        )
        .await;
}

/// The dead-man switch as it was armed.
struct Armed {
    /// When the device took the commands that arm it, by Nocturne's clock.
    at: i64,
    /// The same moment by a clock nobody sets. The one of the PC can be put
    /// right, or wrong, while the change runs; the device counts its minutes
    /// all the same.
    since: Instant,
    /// What the device answered, without the questions it asked on the way
    /// and the answers typed to them: on IOS the time it will reload, by its
    /// own clock — which nothing says agrees with Nocturne's.
    said: Vec<String>,
}

/// How much later than its time a device is given to fire, before a switch is
/// taken to be gone: it counts from when it read the command, and not always
/// to the second.
const LATE: Duration = Duration::from_secs(60);

impl Armed {
    fn now(said: Vec<String>) -> Armed {
        Armed {
            at: now_ms(),
            since: Instant::now(),
            said,
        }
    }

    /// When it was armed, by Nocturne's clock as it is set now: as it was
    /// written down, unless somebody has put the clock to another time since.
    fn at_by_the_clock_now(&self) -> i64 {
        let ran = i64::try_from(self.since.elapsed().as_millis()).unwrap_or(i64::MAX);
        let at = now_ms().saturating_sub(ran);
        if (at - self.at).abs() < 5_000 {
            self.at
        } else {
            at
        }
    }

    /// Its minutes are over.
    fn is_due(&self, guard: &GuardPlan) -> bool {
        self.since.elapsed() >= minutes(guard)
    }

    /// Its minutes are well over: on a device that answers it has fired, or
    /// somebody has cancelled it there.
    fn is_gone(&self, guard: &GuardPlan) -> bool {
        self.since.elapsed() >= minutes(guard) + LATE
    }
}

fn minutes(guard: &GuardPlan) -> Duration {
    Duration::from_secs(u64::from(guard.minutes) * 60)
}

/// Why the dead-man switch is not known to be armed.
struct NotArmed {
    why: String,
    /// It may run all the same: the device took a command before the one it
    /// refused, or one whose answer never came.
    perhaps: bool,
    /// The session died over it.
    lost: Option<DriverError>,
}

impl NotArmed {
    fn no(why: impl Into<String>) -> NotArmed {
        NotArmed {
            why: why.into(),
            perhaps: false,
            lost: None,
        }
    }
}

async fn arm(cli: &mut Cli, guard: &GuardPlan) -> Result<(String, Armed), NotArmed> {
    if guard.arm.is_empty() {
        return Err(NotArmed::no("the device type defines no command to arm it"));
    }
    // With nothing to send, the disarm step would report the switch
    // cancelled and the change would be saved over a switch still armed.
    if guard.disarm.is_empty() {
        return Err(NotArmed::no(
            "the device type defines no command to cancel it, so it would fire after every change",
        ));
    }
    let mut said = Vec::new();
    for (taken, command) in guard.arm.iter().enumerate() {
        let output = cli.session().exec(command).await.map_err(|err| NotArmed {
            why: err.to_string(),
            perhaps: true,
            lost: session_lost(&err).then_some(err),
        })?;
        if let Some(error) = output.error {
            return Err(NotArmed {
                perhaps: taken > 0,
                ..NotArmed::no(format!("`{command}`: {error}"))
            });
        }
        said.extend(statements(&cli.platform, &output.output));
    }
    let armed = Armed::now(said);
    let detail = format!(
        "{} armed for {} minutes — if this change cuts the session, {}{}",
        guard.name,
        guard.minutes,
        clause(&guard.effect),
        quoted(&armed.said)
            .map(|said| format!(" (it answered {said})"))
            .unwrap_or_default()
    );
    Ok((detail, armed))
}

/// The lines a device printed in answer to a command, without the questions
/// it asked on the way (the device type's `cli.answers`), the answers typed
/// to them, and whatever it prints unasked.
fn statements(platform: &Platform, output: &str) -> Vec<String> {
    let answers = &platform.profile.cli.answers;
    let questions: Vec<Regex> = answers
        .iter()
        .filter_map(|answer| Regex::new(&answer.prompt).ok())
        .collect();
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| !questions.iter().any(|question| question.is_match(line)))
        .filter(|line| !answers.iter().any(|answer| answer.answer.trim() == *line))
        .filter(|line| !platform.is_unsolicited(line) && !platform.is_prompt(line))
        .map(str::to_string)
        .collect()
}

/// Lines a device said, each quoted: `` `one`, `two` ``.
fn quoted(lines: &[String]) -> Option<String> {
    (!lines.is_empty()).then(|| {
        lines
            .iter()
            .map(|line| format!("`{line}`"))
            .collect::<Vec<_>>()
            .join(", ")
    })
}

/// A sentence a device type wrote (`config.guard.effect`), made into a
/// clause that goes on after a comma: no full stop, and no capital unless
/// the word is a name.
pub(crate) fn clause(sentence: &str) -> String {
    let text = sentence.trim().trim_end_matches('.');
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(first), Some(second)) if first.is_uppercase() && second.is_lowercase() => {
            format!("{}{}", first.to_lowercase(), &text[first.len_utf8()..])
        }
        _ => text.to_string(),
    }
}

/// `2026-12-04 14:05:12 UTC`: a time by Nocturne's clock, in the one zone
/// everybody who reads the record can turn into their own.
pub(crate) fn utc(ms: i64) -> String {
    let seconds = ms.div_euclid(1000);
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // The civil date of a day count (Howard Hinnant, `civil_from_days`).
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

/// When a dead-man switch that is still armed fires and what that does: a
/// clause that follows its name. One whose time has come while Nocturne was
/// still at work is not said to be about to fire.
fn fires(device: &str, guard: &GuardPlan, armed: &Armed) -> String {
    let own_clock = quoted(&armed.said)
        .map(|said| format!(" (by its own clock, `{device}` answered: {said})"))
        .unwrap_or_default();
    format!(
        "{} at about {} by Nocturne's clock, {} minutes after it was armed{own_clock}: {}",
        if armed.is_due(guard) {
            "was due"
        } else {
            "fires"
        },
        utc(guard.fires_at(armed.at_by_the_clock_now())),
        guard.minutes,
        clause(&guard.effect)
    )
}

/// The same for a switch that is left armed on purpose, and what not to do
/// until it fires.
fn still_the_way_back(run: &Run<'_>, guard: &GuardPlan, armed: &Armed) -> String {
    format!(
        "{}. Nothing has been saved. Cancel it ({}) only once the configuration has been put right by hand: until then it is the way back.",
        run.fires(guard, armed),
        cancelling(guard)
    )
}

/// What is said at the end of a change that armed no switch on a device where
/// an earlier one had left its own.
fn left_by_another(device: &str, other: &db::ArmedGuard) -> String {
    format!(
        "The {} `{}` left armed on `{device}` was not cancelled: unless somebody does ({}), it {} at about {} by Nocturne's clock: {}.",
        other.guard.name,
        other.title,
        cancelling(&other.guard),
        if other.fires_at() > now_ms() {
            "fires"
        } else {
            "was due"
        },
        utc(other.fires_at()),
        clause(&other.guard.effect)
    )
}

/// What is said of a switch that was armed for a change Nocturne did not live
/// to finish.
pub(crate) fn left_behind(device: &str, armed: &db::ArmedGuard) -> String {
    let (guard, at) = (&armed.guard, armed.fires_at());
    let (when, what_now) = if at > now_ms() {
        (
            "fires",
            format!(
                "Cancel it ({}) only if the device is to stay as it is now.",
                cancelling(guard)
            ),
        )
    } else {
        (
            "was due",
            "Unless somebody cancelled it there, that has happened by now: look at what the device holds before you do anything else.".to_string(),
        )
    };
    format!(
        "The {} of `{device}` was armed before the change was sent, and nothing says that it was cancelled since: it {when} at about {} by Nocturne's clock ({}). {what_now}",
        guard.name,
        utc(at),
        clause(&guard.effect),
    )
}

/// The commands that cancel a dead-man switch, quoted.
pub(crate) fn cancelling(guard: &GuardPlan) -> String {
    guard
        .disarm
        .iter()
        .map(|command| format!("`{command}`"))
        .collect::<Vec<_>>()
        .join(", then ")
}

/// Why a dead-man switch is still armed after it was to be cancelled.
enum StillArmed {
    /// The device refused the command, and said why.
    Refused(String),
    /// The session was lost: whether the command arrived is not known.
    Lost(DriverError),
}

/// Cancel the dead-man switch. A device that answers long after its switch
/// was due has none any more, whatever it makes of the command.
async fn disarm(
    run: &mut Run<'_>,
    cli: &mut Cli,
    guard: &GuardPlan,
    armed: &Armed,
) -> Result<(), StillArmed> {
    for command in &guard.disarm {
        let still = match cli.session().exec(command).await {
            Ok(output) => match output.error {
                None => continue,
                Some(error) => StillArmed::Refused(format!("`{command}`: {error}")),
            },
            Err(err) if session_lost(&err) => StillArmed::Lost(err),
            Err(err) => StillArmed::Refused(err.to_string()),
        };
        if matches!(still, StillArmed::Refused(_)) && armed.is_gone(guard) {
            break;
        }
        let detail = match &still {
            StillArmed::Refused(why) => format!("{why} — {} is still armed", guard.name),
            StillArmed::Lost(err) => {
                format!("{err} — whether {} is still armed is not known", guard.name)
            }
        };
        run.step("disarm guard", false, detail);
        return Err(still);
    }
    db::guard_cancelled(run.app, &run.device_id);
    let detail = if armed.is_due(guard) {
        // That it fired is not claimed: somebody may have cancelled it there.
        format!(
            "{} no longer armed: it was due at about {}, and the device answers",
            guard.name,
            utc(guard.fires_at(armed.at_by_the_clock_now()))
        )
    } else {
        format!("{} cancelled", guard.name)
    };
    run.step("disarm guard", true, detail);
    Ok(())
}

/// Everything undoing a change on one device needs to know about it.
struct Undo<'a> {
    app: &'a App,
    plan: &'a Plan,
    /// The running configuration from before the change, with what the device
    /// keeps apart from it where the change is about that (`about_apart`).
    before: &'a str,
    about_apart: bool,
    settings: &'a Settings,
    syntax: Syntax,
    armed: Option<&'a Armed>,
    /// The switch an earlier change had left armed, to undo what is still on
    /// the device: "as it was before this change" is then as that one left it.
    inherited: Option<&'a db::ArmedGuard>,
    /// A switch an earlier change left armed and this one did not replace: the
    /// plan has none of its own.
    other: Option<&'a db::ArmedGuard>,
}

impl Undo<'_> {
    /// The dead-man switch, if one was armed for this change.
    fn guarded(&self) -> Option<(&Armed, &GuardPlan)> {
        Some((self.armed?, self.plan.guard.as_ref()?))
    }

    /// The same, as long as it can still be armed on a device that answers.
    fn still_guarded(&self) -> Option<(&Armed, &GuardPlan)> {
        self.guarded()
            .filter(|(armed, guard)| !armed.is_gone(guard))
    }
}

/// Nothing was sent, because the dead-man switch could not be armed (`said`)
/// — but the device may have taken the command, and would then reload over
/// nothing. It is cancelled there, unless an earlier change needs it: which of
/// the two switches runs is not known, and either is that one's way back.
async fn perhaps_armed(
    mut run: Run<'_>,
    cli: Cli,
    undo: &Undo<'_>,
    said: String,
    lost: Option<DriverError>,
) -> TargetResult {
    let device = run.device_name.clone();
    let Some((armed, guard)) = undo.guarded() else {
        run.fail(TargetState::Failed, said);
        return run.result;
    };
    if let Some(earlier) = undo.inherited {
        db::guard_armed(
            run.app,
            &run.device_id,
            &db::ArmedGuard {
                guard: guard.clone(),
                armed_at: armed.at_by_the_clock_now(),
                ..earlier.clone()
            },
        );
        let words = still_the_way_back(&run, guard, armed);
        run.step(
            "guard",
            true,
            format!("left armed: at the latest it {words}"),
        );
        run.fail(
            TargetState::Failed,
            format!(
                "{said}. The {} `{}` left armed on `{device}` is not cancelled, because what that change left is still there: at the latest it {words}",
                guard.name, earlier.title
            ),
        );
        finish(&mut run, cli, undo.settings).await;
        return run.result;
    }
    let (cli, cancelled) = cancel(&mut run, cli, undo, lost).await;
    match cancelled {
        Ok(()) => run.fail(
            TargetState::Failed,
            format!(
                "{said}. `{device}` may have taken the command all the same, so it was cancelled there."
            ),
        ),
        Err(why) => {
            let fires = run.fires(guard, armed);
            run.step("guard", false, format!("may be armed: it then {fires}"));
            run.fail(
                TargetState::GuardFired,
                format!(
                    "{said}. `{device}` may have taken the command all the same, and that could not be cancelled ({why}): if it did, the {} {fires}. There is nothing for it to undo: cancel it by hand ({}) before then, or the device reloads all the same.",
                    guard.name,
                    cancelling(guard)
                ),
            );
        }
    }
    if let Some(cli) = cli {
        finish(&mut run, cli, undo.settings).await;
    }
    run.result
}

/// Write down how undoing the change ended (`said` is why it had to be), and
/// see to the dead-man switch.
///
/// A device that is back as it was has its switch cancelled before anything
/// else. One the rollback could not put back keeps it: the reload into the
/// saved configuration is the one way back that is left, so it is neither
/// cancelled nor overtaken by a save. So does one that is back as an earlier
/// change left it, waiting for the same. Whenever a switch stays armed the
/// words say when the device reloads, and what a person has to do about it.
async fn conclude(
    mut run: Run<'_>,
    cli: Cli,
    undo: &Undo<'_>,
    said: String,
    restored: Result<(), String>,
) -> TargetResult {
    let device = run.device_name.clone();
    let so_far = said.trim_end_matches('.').to_string();
    // What was kept as the configuration after the change is not what the
    // device holds any more.
    run.result.after_version_id = None;
    let left = match restored {
        Ok(()) => {
            if let (Some(earlier), Some((armed, guard))) = (undo.inherited, undo.still_guarded()) {
                db::guard_armed(
                    run.app,
                    &run.device_id,
                    &db::ArmedGuard {
                        guard: guard.clone(),
                        armed_at: armed.at_by_the_clock_now(),
                        ..earlier.clone()
                    },
                );
                let words = still_the_way_back(&run, guard, armed);
                run.step("guard", true, format!("left armed: it {words}"));
                run.fail(
                    TargetState::RolledBack,
                    format!(
                        "{so_far}. `{device}` is back as it was before this change, which is as `{}` left it. Its {} is left armed to undo that, and {words}",
                        earlier.title, guard.name
                    ),
                );
                finish(&mut run, cli, undo.settings).await;
                return run.result;
            }
            let (cli, cancelled) = cancel(&mut run, cli, undo, None).await;
            let error = match (cancelled, undo.guarded()) {
                (Err(why), Some((armed, guard))) => {
                    let fires = run.fires(guard, armed);
                    run.step("guard", true, format!("left armed: it {fires}"));
                    format!(
                        "{so_far}. `{device}` is back as it was before the change, but its {} could not be cancelled ({why}) and is still armed: it {fires}. Nothing is left for it to undo: cancel it by hand ({}) before then, or the device reloads all the same.",
                        guard.name,
                        cancelling(guard)
                    )
                }
                _ => match (undo.inherited, undo.other) {
                    // Its time came while this was being undone: what the
                    // earlier change left is there again, and no switch is.
                    (Some(earlier), _) if undo.guarded().is_some() => format!(
                        "{so_far}. `{device}` is back as it was before this change, which is as `{}` left it, and no dead-man switch is armed any more to undo that: put it right, or it stays like this.",
                        earlier.title
                    ),
                    (_, Some(other)) => format!(
                        "{so_far}. `{device}` is back as it was before this change. {}",
                        left_by_another(&device, other)
                    ),
                    _ => said,
                },
            };
            run.fail(TargetState::RolledBack, error);
            if let Some(cli) = cli {
                finish(&mut run, cli, undo.settings).await;
            }
            return run.result;
        }
        Err(left) => left,
    };
    let words = match (undo.still_guarded(), undo.guarded(), undo.other) {
        (Some((armed, guard)), ..) => {
            let words = still_the_way_back(&run, guard, armed);
            run.step("guard", true, format!("left armed: it {words}"));
            format!("Its {} is left armed and {words}", guard.name)
        }
        (None, Some((armed, guard)), _) => {
            db::guard_cancelled(run.app, &run.device_id);
            format!(
                "Its {} {}. The device has answered since, so that is over, and nothing has been saved: `{device}` stays like this until somebody puts it right.",
                guard.name,
                fires(&device, guard, armed)
            )
        }
        (None, None, Some(other)) => format!(
            "This change armed no dead-man switch and nothing has been saved. {}",
            left_by_another(&device, other)
        ),
        (None, None, None) => format!(
            "No dead-man switch was armed and nothing has been saved: `{device}` stays like this until somebody puts it right."
        ),
    };
    run.fail(
        TargetState::RollbackFailed,
        format!("{so_far}. The rollback failed: {left}. {words}"),
    );
    finish(&mut run, cli, undo.settings).await;
    run.result
}

/// Cancel the dead-man switch of a device that is as it was, reaching the
/// device again when the session is lost (`lost`: before this) or dies on the
/// way: a switch forgotten there reloads a device that has nothing wrong with
/// it. Gives back the session, if there still is one, and why the switch is
/// still armed.
async fn cancel(
    run: &mut Run<'_>,
    mut cli: Cli,
    undo: &Undo<'_>,
    lost: Option<DriverError>,
) -> (Option<Cli>, Result<(), String>) {
    let Some((armed, guard)) = undo.guarded() else {
        return (Some(cli), Ok(()));
    };
    let lost = match lost {
        Some(err) => err,
        None => match disarm(run, &mut cli, guard, armed).await {
            Ok(()) => return (Some(cli), Ok(())),
            Err(StillArmed::Refused(why)) => return (Some(cli), Err(why)),
            Err(StillArmed::Lost(err)) => err,
        },
    };
    let Some(mut cli) = reconnect(run, cli, undo).await else {
        return (
            None,
            Err(format!(
                "the session was lost, {lost}, and the device could not be reached again"
            )),
        );
    };
    let cancelled = match disarm(run, &mut cli, guard, armed).await {
        Ok(()) => Ok(()),
        Err(StillArmed::Refused(why)) => Err(why),
        Err(StillArmed::Lost(err)) => Err(err.to_string()),
    };
    (Some(cli), cancelled)
}

/// Why a rollback did not put the device back.
enum Unfinished {
    /// What is left: the difference that remains, or why it cannot be told.
    Left(String),
    /// The session was lost before it was done.
    Lost(DriverError),
}

/// Undo the change and check that the device really is back where it was.
///
/// The plan's own rollback goes first where the change may be whole on the
/// device (`from_the_plan`). It is not sent again to a device it was sent to
/// already: what is left there is worked out from what the device holds, as
/// it is after the plan's rollback when that was not enough.
async fn roll_back(
    run: &mut Run<'_>,
    cli: &mut Cli,
    undo: &Undo<'_>,
    from_the_plan: bool,
) -> Result<(), Unfinished> {
    let Undo {
        app,
        plan,
        before,
        about_apart,
        syntax,
        ..
    } = *undo;
    let device = run.device_name.clone();
    let failed = |err: DriverError, doing: &str| {
        if session_lost(&err) {
            Unfinished::Lost(err)
        } else {
            Unfinished::Left(format!(
                "what `{device}` holds now is not known: {doing} ({err})"
            ))
        }
    };
    if !from_the_plan {
        run.step(
            "rollback",
            true,
            "working out what is left to undo from what the device holds now",
        );
    } else if plan.rollback.is_empty() {
        // Nothing was derived at planning time; derive it from where we are now.
        run.step(
            "rollback",
            false,
            "the plan carries no rollback commands; working out what to undo from the device",
        );
    } else {
        match cli.session().configure(&plan.rollback).await {
            Ok(result) => {
                run.sent(&result.lines);
                if let Some(at) = result.failed_at {
                    run.step(
                        "rollback",
                        false,
                        format!(
                            "the device rejected `{}` while undoing the change",
                            plan.rollback.get(at).map(String::as_str).unwrap_or("?")
                        ),
                    );
                }
            }
            Err(err) => {
                run.step("rollback", false, err.to_string());
                return Err(failed(
                    err,
                    "the session failed while it was being put back",
                ));
            }
        }
    }

    // Did it actually come back?
    for attempt in 0..2 {
        let now = match apart::read(app, cli, about_apart).await {
            Ok(running) => running.whole(),
            Err(err) => {
                run.step(
                    "rollback",
                    false,
                    format!("the configuration could not be read back: {err}"),
                );
                return Err(failed(err, "its configuration could not be read back"));
            }
        };
        run.hide.learn(&now);
        let differences = compare::differences_of(before, &now, syntax);
        if differences.is_empty() {
            run.step(
                "rollback",
                true,
                "the running configuration is back to what it was before the change",
            );
            return Ok(());
        }
        if attempt == 1 {
            let remaining = differences.describe(8, &run.hide);
            run.step(
                "rollback",
                false,
                format!("the device is still not what it was before the change — {remaining}"),
            );
            return Err(Unfinished::Left(format!(
                "`{device}` is still not what it was before the change — {remaining}"
            )));
        }
        // Second try: ask the engine for the difference from here.
        let second = cli.platform.profile.config.remediate(&now, before);
        run.hide.learn_lines(&second.commands);
        // One line that cannot be typed is no reason to leave the others
        // undone. What is missing is found when the device is read once more.
        let (commands, left_out) = typed::way_back(second.commands, &cli.platform, &run.hide);
        if let Some(warning) = typed::lost_warning(&left_out, &device) {
            run.step("rollback", false, warning);
        }
        if !second.supported || commands.is_empty() {
            let remaining = differences.describe(8, &run.hide);
            run.step(
                "rollback",
                false,
                format!(
                    "the device is not what it was before the change and no further commands could be derived — {remaining}"
                ),
            );
            return Err(Unfinished::Left(format!(
                "`{device}` is not what it was before the change and no command could be worked out to put it back — {remaining}"
            )));
        }
        run.step(
            "rollback",
            true,
            format!(
                "{} more commands derived from the device to finish undoing the change",
                commands.len()
            ),
        );
        match cli.session().configure(&commands).await {
            Ok(result) => run.sent(&result.lines),
            Err(err) => {
                run.step("rollback", false, err.to_string());
                return Err(failed(
                    err,
                    "the session failed while it was being put back",
                ));
            }
        }
    }
    Err(Unfinished::Left(format!(
        "`{device}` is still not what it was before the change"
    )))
}

/// Nothing is sent to undo a change on this device type (`why`). Read what is
/// on the device now, and say it: which lines are in, which are not, what is
/// different. `failure` is what went wrong.
///
/// A dead-man switch that was armed is the one way back there is, so it stays
/// armed as it does after a rollback that failed.
async fn leave_as_is(
    mut run: Run<'_>,
    mut cli: Cli,
    undo: &Undo<'_>,
    why: &str,
    failure: &str,
) -> TargetResult {
    // Read again even when verification has just done so: a check that failed
    // is often a device still busy with what it was told.
    let changed = match apart::read(run.app, &mut cli, undo.about_apart).await {
        Ok(found) => {
            let now = found.whole();
            run.hide.learn(&now);
            run.result.after_version_id =
                store_after(run.app, &run.device_id, &found.printed, run.change_id);
            Ok(run.difference(undo.before, &now))
        }
        Err(err) => Err(err.to_string()),
    };
    let on_it = what_is_in(
        undo.plan.commands.len(),
        run.accepted,
        run.uncommitted,
        run.result.failed_line,
    );
    // It may end in the device's own words, full stop and all.
    let failure = failure.trim_end_matches('.');
    if run.accepted == Some(0) && changed == Ok(false) {
        let said =
            format!("{failure}. {on_it} The configuration reads the same as before the change.");
        if undo.guarded().is_some() {
            return conclude(run, cli, undo, said, Ok(())).await;
        }
        run.fail(TargetState::Failed, said);
        finish(&mut run, cli, undo.settings).await;
        return run.result;
    }
    let read = match changed {
        Ok(true) => "What is different in its configuration is shown with this record.".to_string(),
        Ok(false) => "Its configuration reads the same as before, which does not prove that nothing changed: a device leaves some values (passwords, for one) out of what it prints.".to_string(),
        Err(err) => format!(
            "Its configuration could not be read afterwards ({err}), so what is different on it is not known: look at it."
        ),
    };
    run.step(
        "way back",
        false,
        format!("nothing was sent to undo the change. {on_it} {read} {why}"),
    );
    let switch = match (undo.still_guarded(), undo.guarded(), undo.other) {
        (Some((armed, guard)), ..) => {
            let words = still_the_way_back(&run, guard, armed);
            run.step("guard", true, format!("left armed: it {words}"));
            format!(" Its {} is left armed and {words}", guard.name)
        }
        (None, Some((armed, guard)), _) => {
            db::guard_cancelled(run.app, &run.device_id);
            format!(
                " Its {} {}. The device has answered since, so that is over.",
                guard.name,
                fires(&run.device_name, guard, armed)
            )
        }
        (None, None, Some(other)) => format!(" {}", left_by_another(&run.device_name, other)),
        (None, None, None) => String::new(),
    };
    run.fail(
        TargetState::LeftAsIs,
        format!("{failure}. {on_it} Nothing was sent to undo the change. {read}{switch}"),
    );
    finish(&mut run, cli, undo.settings).await;
    run.result
}

/// Which of the `total` lines the device has, as sentences.
fn what_is_in(
    total: usize,
    accepted: Option<usize>,
    uncommitted: bool,
    refused: Option<usize>,
) -> String {
    let lines = |from: usize, to: usize| {
        if from == to {
            format!("line {from}")
        } else {
            format!("lines {from} to {to}")
        }
    };
    let Some(accepted) = accepted else {
        return "How many of the lines reached the device is not known.".into();
    };
    let mut said = match accepted {
        _ if uncommitted => {
            "The lines were never committed, so none of them took effect.".to_string()
        }
        0 => "None of the lines was accepted.".to_string(),
        1 if total == 1 => "The line was accepted and is on the device.".to_string(),
        all if all == total => format!("All {total} lines were accepted and are on the device."),
        some => format!(
            "The device accepted {} of {total} and has {}.",
            lines(1, some),
            if some == 1 { "it" } else { "them" }
        ),
    };
    if let Some(at) = refused {
        said.push_str(&format!(" It refused line {}.", at + 1));
        if at + 1 < total {
            let rest = lines(at + 2, total);
            let (first, tail) = rest.split_at(1);
            said.push_str(&format!(
                " {}{tail} {} not sent.",
                first.to_uppercase(),
                if at + 2 == total { "was" } else { "were" }
            ));
        }
    }
    said
}

/// A session that died before the change was over.
struct Loss {
    /// What was going on: a clause that follows "the session was lost".
    when: String,
    err: DriverError,
    /// Why the change was being undone already, when it was.
    failure: Option<String>,
    /// What else may be the case on a device that does not answer again: a
    /// sentence.
    or_else: Option<String>,
}

impl Loss {
    fn of_the_change(err: DriverError) -> Loss {
        Loss {
            when: "while the change was being made".into(),
            err,
            failure: None,
            or_else: None,
        }
    }

    /// After the configuration was read back, with no switch armed to say
    /// whether the way in is still open.
    fn of_the_checks(err: DriverError) -> Loss {
        Loss {
            when: "while the change was being checked".into(),
            ..Loss::of_the_change(err)
        }
    }

    /// Before a verified change was heard to have its dead-man switch
    /// cancelled.
    fn of_the_switch(err: DriverError, guard: &GuardPlan) -> Loss {
        Loss {
            when: format!(
                "after the change had passed its checks, before its {} was cancelled",
                guard.name
            ),
            err,
            failure: None,
            or_else: Some(format!(
                "If the device did take {}, that does not happen and it keeps the change, which is not saved.",
                cancelling(guard)
            )),
        }
    }

    fn of_the_rollback(err: DriverError, failure: String) -> Loss {
        Loss {
            when: "while it was being undone".into(),
            err,
            failure: Some(failure),
            or_else: None,
        }
    }
}

/// Let go of a session that died (and of the device's lock) and reach the
/// device again, as often as the settings say.
async fn reconnect(run: &mut Run<'_>, mut cli: Cli, undo: &Undo<'_>) -> Option<Cli> {
    let Undo { app, settings, .. } = *undo;
    take_transcript(run, &mut cli, settings);
    drop(cli);
    let (device_id, device) = (run.device_id.clone(), run.device_name.clone());
    let attempts = settings.reconnect_attempts.clamp(1, 10);
    let interval = Duration::from_secs(settings.reconnect_interval_s.clamp(1, 120) as u64);
    for attempt in 1..=attempts {
        tokio::time::sleep(interval).await;
        match connect::cli(
            app,
            &device_id,
            CliOptions {
                wait: Duration::from_secs(settings.connect_wait_s.clamp(1, 600) as u64),
                ..CliOptions::default()
            },
        )
        .await
        {
            Ok(cli) => {
                run.step(
                    "reconnect",
                    true,
                    format!("reached `{device}` again on attempt {attempt}"),
                );
                return Some(cli);
            }
            Err(error) => run.step(
                "reconnect",
                false,
                format!("attempt {attempt} of {attempts}: {}", error.message),
            ),
        }
    }
    None
}

/// The session was lost (`story`) and there is no other: say what the device is
/// about to do by itself. `or_else` is what else may be the case: a sentence.
fn out_of_reach(
    mut run: Run<'_>,
    undo: &Undo<'_>,
    story: &str,
    or_else: Option<String>,
    by_hand: bool,
) -> TargetResult {
    let device = run.device_name.clone();
    match undo.guarded() {
        Some((armed, guard)) => {
            let fires = run.fires(guard, armed);
            run.step("guard", true, format!("left armed: it {fires}"));
            let or_else = or_else
                .map(|sentence| format!(" {sentence}"))
                .unwrap_or_default();
            run.fail(
                TargetState::GuardFired,
                format!(
                    "{story} and `{device}` could not be reached again. Its {} {fires}. Nothing has been saved, so the device comes back as it was last saved.{or_else}",
                    guard.name
                ),
            );
        }
        // No way back is offered, and a device that keeps every line by itself
        // does not lose these when it restarts.
        None if by_hand => run.fail(
            TargetState::LeftAsIs,
            format!(
                "{story}, `{device}` is unreachable and no dead-man switch was armed. Check it: its configuration may be half-changed.{}",
                undo.other
                    .map(|other| format!(" {}", left_by_another(&device, other)))
                    .unwrap_or_default()
            ),
        ),
        None => run.fail(
            TargetState::Failed,
            format!(
                "{story}, `{device}` is unreachable and no dead-man switch was armed. Check it: its configuration may be half-changed, and nothing has been saved. Once it answers, \"Roll back…\" on this change works out the way back from what it holds then.{}",
                undo.other
                    .map(|other| format!(" {}", left_by_another(&device, other)))
                    .unwrap_or_default()
            ),
        ),
    }
    run.result
}

/// The session died before the change was over: reconnect and undo it, or
/// report what the device is about to do by itself.
async fn lost(mut run: Run<'_>, cli: Cli, undo: &Undo<'_>, loss: Loss) -> TargetResult {
    let Loss {
        when,
        err,
        failure,
        or_else,
    } = loss;
    let device = run.device_name.clone();
    let story = match &failure {
        Some(failure) => format!(
            "{}. Then the session was lost {when} ({err})",
            failure.trim_end_matches('.')
        ),
        None => format!("the session was lost {when} ({err})"),
    };
    let no_way_back = cli
        .platform
        .profile
        .config
        .why_not_computed()
        .map(str::to_string);
    let Some(mut cli) = reconnect(&mut run, cli, undo).await else {
        return out_of_reach(run, undo, &story, or_else, no_way_back.is_some());
    };
    if let Some(why) = no_way_back {
        let story = format!("{story}; `{device}` was reached again");
        return leave_as_is(run, cli, undo, &why, &story).await;
    }
    let restored = match roll_back(&mut run, &mut cli, undo, failure.is_none()).await {
        Ok(()) => Ok(()),
        Err(Unfinished::Left(left)) => Err(left),
        Err(Unfinished::Lost(err)) => Err(format!(
            "what `{device}` holds now is not known: the session was lost again while it was being put back ({err})"
        )),
    };
    let story = format!(
        "{story}; `{device}` was reached again and {}",
        if restored.is_ok() {
            "put back as it was"
        } else {
            "could not be put back completely"
        }
    );
    conclude(run, cli, undo, story, restored).await
}

/// Take the (redacted) transcript off a session.
fn take_transcript(run: &mut Run<'_>, cli: &mut Cli, settings: &Settings) {
    if !settings.keep_transcripts {
        return;
    }
    let text = cli.take_transcript();
    let mut redacted = run.hide.transcript(&text);
    const LIMIT: usize = 200_000;
    if redacted.len() > LIMIT {
        let cut = redacted
            .char_indices()
            .nth(LIMIT)
            .map(|(at, _)| at)
            .unwrap_or(redacted.len());
        redacted.truncate(cut);
        redacted.push_str("\n… (transcript truncated)\n");
    }
    run.result.transcript.push_str(&redacted);
}

async fn finish(run: &mut Run<'_>, mut cli: Cli, settings: &Settings) {
    take_transcript(run, &mut cli, settings);
    cli.close().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_by_nocturnes_clock_is_written_in_utc_with_its_date() {
        // The expected values are `date -u -d @SECONDS`, not this function.
        for (seconds, written) in [
            (0, "1970-01-01 00:00:00 UTC"),
            (951_782_400, "2000-02-29 00:00:00 UTC"),
            (1_709_208_000, "2024-02-29 12:00:00 UTC"),
            (1_796_355_690, "2026-12-04 03:41:30 UTC"),
            (4_107_542_399, "2100-02-28 23:59:59 UTC"),
            (-86_400, "1969-12-31 00:00:00 UTC"),
        ] {
            assert_eq!(utc(seconds * 1000 + 999), written, "{seconds}");
        }
    }

    /// The clock of the PC put an hour on, an hour back, or left alone, since
    /// the device was told to reload.
    #[test]
    fn a_switch_is_timed_by_the_minutes_that_passed_and_not_by_the_clock_of_the_pc() {
        let guard = GuardPlan {
            name: "reload timer".into(),
            minutes: 10,
            arm: vec!["reload in 10".into()],
            disarm: vec!["reload cancel".into()],
            effect: "The device reloads.".into(),
        };
        for hours in [-1, 1] {
            let mut armed = Armed::now(Vec::new());
            armed.at += hours * 3_600_000;
            assert!(!armed.is_due(&guard) && !armed.is_gone(&guard), "{hours}");
            assert!((now_ms() - armed.at_by_the_clock_now()).abs() < 5_000);
            assert!(fires("SW1", &guard, &armed).starts_with("fires at about "));
        }
        let mut armed = Armed::now(Vec::new());
        armed.at -= 1_500;
        assert_eq!(
            armed.at_by_the_clock_now(),
            armed.at,
            "what was written down stands"
        );
    }

    #[test]
    fn what_a_device_answered_when_its_guard_was_armed_leaves_out_the_questions_and_answers() {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let ios = registry.get("cisco_ios").expect("the IOS device type");
        // What the lab router's console gives back for `reload in 5` with an
        // unsaved configuration, as the session reads it.
        let output = "System configuration has been modified. Save? [yes/no]:\nno\nReload scheduled for 00:05:12 UTC Mon Mar 1 1993 (in 5 minutes) by console\nReload reason: Reload Command\nProceed with reload? [confirm]\n\n*Mar  1 00:00:12.000: %SYS-5-CONFIG_I: Configured from console by console";
        assert_eq!(
            statements(&ios, output),
            [
                "Reload scheduled for 00:05:12 UTC Mon Mar 1 1993 (in 5 minutes) by console",
                "Reload reason: Reload Command",
            ]
        );
        assert_eq!(
            statements(&ios, "Proceed with reload? [confirm]\n"),
            [] as [&str; 0]
        );
    }

    #[test]
    fn a_device_types_sentence_goes_on_after_a_comma() {
        assert_eq!(
            clause("The device reloads and comes back with its saved configuration."),
            "the device reloads and comes back with its saved configuration"
        );
        assert_eq!(clause("IOS reloads by itself"), "IOS reloads by itself");
        assert_eq!(clause(""), "");
    }
}
