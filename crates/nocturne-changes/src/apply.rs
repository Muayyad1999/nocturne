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

use std::time::Duration;

use futures::StreamExt;
use futures::stream::FuturesUnordered;
use nocturne_app::connect::{self, Cli, CliOptions};
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::jobs::JobCtx;
use nocturne_app::util::now_ms;
use nocturne_app::{App, inventory};
use nocturne_drivers::hier::{self, ConfigTree, Syntax};
use nocturne_drivers::profile::Platform;
use nocturne_drivers::session::DriverError;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::apart;
use crate::compare;
use crate::db;
use crate::model::{
    Change, ChangeState, Check, GuardPlan, Options, Plan, Step, TargetResult, TargetState,
};
use crate::names;
use crate::plan::predict;
use crate::redact::Hider;
use crate::settings::Settings;
use crate::verify;

/// Apply every target of a change, in order, `options.parallel` at a time.
pub async fn run(app: App, ctx: JobCtx, change_id: String) -> AppResult<Value> {
    let mut change = db::get(&app, &change_id)?;
    let options = change.options.clone();
    let settings = Settings::read(&app);
    let parallel = (options.parallel.max(1) as usize).min(settings.parallel_limit.max(1) as usize);

    let planned: Vec<(usize, String, Plan, Option<String>)> = change
        .targets
        .iter()
        .enumerate()
        .filter_map(|(index, target)| {
            target.plan.clone().map(|plan| {
                (
                    index,
                    target.device_id.clone(),
                    plan,
                    verify::exact_configuration(&target.intent),
                )
            })
        })
        .collect();
    if planned.len() != change.targets.len() {
        return Err(AppError::conflict(
            "some devices in this change have no plan; plan the change again before applying it",
        ));
    }
    for target in &mut change.targets {
        target.result = Some(TargetResult {
            state: TargetState::Pending,
            redacted: true,
            ..TargetResult::default()
        });
    }
    db::store(&app, &mut change)?;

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
            let (index, device_id, plan, exact) = planned[next].clone();
            next += 1;
            let app = app.clone();
            let ctx = ctx.clone();
            let change_id = change_id.clone();
            let title = change.title.clone();
            let options = options.clone();
            let settings = settings.clone();
            in_flight.push(async move {
                let result = apply_device(
                    &app,
                    &ctx,
                    (&change_id, &title),
                    &device_id,
                    &plan,
                    exact.as_deref(),
                    &options,
                    &settings,
                )
                .await;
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
                change.title,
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
        if let Some(target) = change.targets.get_mut(index) {
            target.result = Some(result);
        }
        db::store(&app, &mut change)?;
        app.publish("changes.changed", &db::summary(&app, &change));
        if failed && options.stop_on_failure {
            stop = true;
        }
        if ctx.is_cancelled() {
            cancelled = true;
            stop = true;
        }
    }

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
    let summary = db::save(&app, &mut change)?;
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
    Ok(json!({"change_id": change.id, "state": summary.state, "devices": states}))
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
fn outcome(change: &Change) -> ChangeState {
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
    if applied > 0 {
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
    device_id: String,
    device_name: String,
    result: TargetResult,
    hide: Hider,
}

impl Run<'_> {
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
    matches!(
        err,
        DriverError::Closed { .. } | DriverError::Channel(_) | DriverError::Timeout { .. }
    )
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
async fn apply_device(
    app: &App,
    ctx: &JobCtx,
    (change_id, title): (&str, &str),
    device_id: &str,
    plan: &Plan,
    exact: Option<&str>,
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
    run.hide = Hider::for_platform(&cli.platform);
    run.hide.learn_lines(&plan.commands);
    run.hide.learn_lines(&plan.rollback);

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
    let inherited = db::guard_left(app, device_id, &printed, syntax)
        .ok()
        .flatten()
        .filter(|left| left.needed)
        .map(|left| left.armed);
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
                    let armed = Armed {
                        at: now_ms(),
                        said: Vec::new(),
                    };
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
                    };
                    return perhaps_armed(run, cli, &undo, said, lost).await;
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
    };

    // 6. Send.
    let sent = cli.session().configure(&plan.commands).await;
    let rejected = match sent {
        Ok(result) => {
            run.sent(&result.lines);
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
                let checks = verify::run_checks(
                    app,
                    &mut cli,
                    plan,
                    exact,
                    &options.verify,
                    &baseline,
                    &before,
                    &after,
                    syntax,
                    &run.hide,
                )
                .await;
                let bad: Vec<String> = checks
                    .iter()
                    .filter(|check| !check.ok)
                    .map(|check| format!("{}: {}", check.name, check.detail))
                    .collect();
                run.result.verification = checks;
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
        match disarm(&mut run, &mut cli, guard).await {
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
                let fires = fires(&device.name, guard, armed);
                run.step("guard", true, format!("left armed: it {fires}"));
                let save = quoted(&cli.platform.profile.config.save)
                    .map(|save| format!(" ({save})"))
                    .unwrap_or_default();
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
    if options.save {
        match cli.session().save().await {
            Ok(outputs) => {
                let error = outputs.iter().find_map(|output| output.error.clone());
                match error {
                    None => run.step("save", true, "written to the startup configuration"),
                    Some(error) => run.step("save", false, error),
                }
            }
            Err(err) => run.step("save", false, err.to_string()),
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
    finish(&mut run, cli, settings).await;
    run.result
}

/// What a verify step that stopped nothing says. A check that could not be
/// made is named apart, so the step never reads as more checks passing than
/// were made.
fn verified(checks: &[Check]) -> String {
    let passed = checks.iter().filter(|check| !check.not_run).count();
    let not_run: Vec<&str> = checks
        .iter()
        .filter(|check| check.not_run)
        .map(|check| check.name.as_str())
        .collect();
    if not_run.is_empty() {
        format!("{passed} checks passed")
    } else {
        format!("{passed} checks passed; not run: {}", not_run.join(", "))
    }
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
    /// What the device answered, without the questions it asked on the way
    /// and the answers typed to them: on IOS the time it will reload, by its
    /// own clock — which nothing says agrees with Nocturne's.
    said: Vec<String>,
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
    let armed = Armed { at: now_ms(), said };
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
/// clause that follows its name.
fn fires(device: &str, guard: &GuardPlan, armed: &Armed) -> String {
    let own_clock = quoted(&armed.said)
        .map(|said| format!(" (by its own clock, `{device}` answered: {said})"))
        .unwrap_or_default();
    format!(
        "fires at about {} by Nocturne's clock, {} minutes after it was armed{own_clock}: {}",
        utc(guard.fires_at(armed.at)),
        guard.minutes,
        clause(&guard.effect)
    )
}

/// The same for a switch that is left armed on purpose, and what not to do
/// until it fires.
fn still_the_way_back(device: &str, guard: &GuardPlan, armed: &Armed) -> String {
    format!(
        "{}. Nothing has been saved. Cancel it ({}) only once the configuration has been put right by hand: until then it is the way back.",
        fires(device, guard, armed),
        cancelling(guard)
    )
}

/// What is said of a switch that was armed for a change Nocturne did not live
/// to finish.
pub(crate) fn left_behind(device: &str, armed: &db::ArmedGuard) -> String {
    let (guard, at) = (&armed.guard, armed.fires_at());
    format!(
        "The {} of `{device}` was armed before the change was sent, and nothing has cancelled it since: it {} at about {} by Nocturne's clock ({}). Cancel it ({}) only if the device is to stay as it is now.",
        guard.name,
        if at > now_ms() { "fires" } else { "fired" },
        utc(at),
        clause(&guard.effect),
        cancelling(guard)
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

/// Cancel the dead-man switch.
async fn disarm(run: &mut Run<'_>, cli: &mut Cli, guard: &GuardPlan) -> Result<(), StillArmed> {
    for command in &guard.disarm {
        let still = match cli.session().exec(command).await {
            Ok(output) => match output.error {
                None => continue,
                Some(error) => StillArmed::Refused(format!("`{command}`: {error}")),
            },
            Err(err) if session_lost(&err) => StillArmed::Lost(err),
            Err(err) => StillArmed::Refused(err.to_string()),
        };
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
    run.step("disarm guard", true, format!("{} cancelled", guard.name));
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
}

impl Undo<'_> {
    /// The dead-man switch, if one was armed for this change.
    fn guarded(&self) -> Option<(&Armed, &GuardPlan)> {
        Some((self.armed?, self.plan.guard.as_ref()?))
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
                armed_at: armed.at,
                ..earlier.clone()
            },
        );
        let words = still_the_way_back(&device, guard, armed);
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
            let fires = fires(&device, guard, armed);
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
            if let (Some(earlier), Some((armed, guard))) = (undo.inherited, undo.guarded()) {
                db::guard_armed(
                    run.app,
                    &run.device_id,
                    &db::ArmedGuard {
                        guard: guard.clone(),
                        armed_at: armed.at,
                        ..earlier.clone()
                    },
                );
                let words = still_the_way_back(&device, guard, armed);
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
                    let fires = fires(&device, guard, armed);
                    run.step("guard", true, format!("left armed: it {fires}"));
                    format!(
                        "{so_far}. `{device}` is back as it was before the change, but its {} could not be cancelled ({why}) and is still armed: it {fires}. Nothing is left for it to undo: cancel it by hand ({}) before then, or the device reloads all the same.",
                        guard.name,
                        cancelling(guard)
                    )
                }
                _ => said,
            };
            run.fail(TargetState::RolledBack, error);
            if let Some(cli) = cli {
                finish(&mut run, cli, undo.settings).await;
            }
            return run.result;
        }
        Err(left) => left,
    };
    let words = match undo.guarded() {
        Some((armed, guard)) => {
            let words = still_the_way_back(&device, guard, armed);
            run.step("guard", true, format!("left armed: it {words}"));
            format!("Its {} is left armed and {words}", guard.name)
        }
        None => format!(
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
    let Some((_, guard)) = undo.guarded() else {
        return (Some(cli), Ok(()));
    };
    let lost = match lost {
        Some(err) => err,
        None => match disarm(run, &mut cli, guard).await {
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
    let cancelled = match disarm(run, &mut cli, guard).await {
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
/// The plan's own way back is for the device the plan predicted. So the device
/// is read first, and where it holds something else (it refused a line, it
/// wrote one in other words, the session died half way) what to send is worked
/// out from what it holds. That is how it goes on, too, where one pass was not
/// enough. `from_the_plan` is false where the plan's own was sent already or
/// is known not to fit.
async fn roll_back(
    run: &mut Run<'_>,
    cli: &mut Cli,
    undo: &Undo<'_>,
    from_the_plan: bool,
) -> Result<(), Unfinished> {
    /// What goes wrong the same way twice goes wrong a third time.
    const PASSES: usize = 2;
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
    }
    let sent_before = !from_the_plan;
    let mut from_the_plan = from_the_plan && !plan.rollback.is_empty();
    let mut sent: Vec<String> = Vec::new();
    for pass in 0..=PASSES {
        let now = match apart::read(app, cli, about_apart).await {
            Ok(running) => Some(running.whole()),
            Err(err) => {
                run.step(
                    "rollback",
                    false,
                    format!("the configuration could not be read back: {err}"),
                );
                if session_lost(&err) || !from_the_plan {
                    return Err(failed(err, "its configuration could not be read back"));
                }
                // There is nothing better to go by.
                None
            }
        };
        let remaining = now.as_deref().map(|now| {
            run.hide.learn(now);
            compare::differences_of(before, now, syntax)
        });
        if remaining
            .as_ref()
            .is_some_and(compare::Differences::is_empty)
        {
            run.step(
                "rollback",
                true,
                "the running configuration is back to what it was before the change",
            );
            return Ok(());
        }
        let remaining = remaining
            .map(|differences| differences.describe(8, &run.hide))
            .unwrap_or_default();
        if pass == PASSES {
            run.step(
                "rollback",
                false,
                format!("the device is still not what it was before the change — {remaining}"),
            );
            return Err(Unfinished::Left(format!(
                "`{device}` is still not what it was before the change — {remaining}"
            )));
        }
        let fits = from_the_plan
            && now
                .as_deref()
                .is_none_or(|now| holds_what_was_predicted(plan, before, now, syntax));
        from_the_plan = false;
        let commands = match now.as_deref() {
            Some(now) if !fits => {
                let to = names::with_the_ports_of(&ConfigTree::parse(now, syntax), before);
                let way = hier::remediate(now, &to, syntax);
                // The same lines again would do the same again.
                if !way.supported || way.commands.is_empty() || way.commands == sent {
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
                run.hide.learn_lines(&way.commands);
                run.step(
                    "rollback",
                    true,
                    if pass == 0 && !sent_before {
                        format!(
                            "{} commands worked out from what the device holds now, which is not what the change was to make of it",
                            way.commands.len()
                        )
                    } else {
                        format!(
                            "{} more commands derived from the device to finish undoing the change",
                            way.commands.len()
                        )
                    },
                );
                way.commands
            }
            _ => plan.rollback.clone(),
        };
        match cli.session().configure(&commands).await {
            Ok(result) => {
                run.sent(&result.lines);
                if let Some(at) = result.failed_at {
                    run.step(
                        "rollback",
                        false,
                        format!(
                            "the device rejected `{}` while undoing the change",
                            commands.get(at).map(String::as_str).unwrap_or("?")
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
        sent = commands;
    }
    Err(Unfinished::Left(format!(
        "`{device}` is still not what it was before the change"
    )))
}

/// Whether the device holds what the plan said it would after the change,
/// which is what the plan's own way back starts from.
fn holds_what_was_predicted(plan: &Plan, before: &str, now: &str, syntax: Syntax) -> bool {
    if plan.predicted_sha256.is_empty() {
        return true;
    }
    let (predicted, _) = predict(before, &plan.commands, syntax);
    compare::differences(&predicted, &ConfigTree::parse(now, syntax)).is_empty()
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
    let Some(mut cli) = reconnect(&mut run, cli, undo).await else {
        match undo.guarded() {
            Some((armed, guard)) => {
                let fires = fires(&device, guard, armed);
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
            None => run.fail(
                TargetState::Failed,
                format!(
                    "{story}, `{device}` is unreachable and no dead-man switch was armed. Check it: its configuration may be half-changed."
                ),
            ),
        }
        return run.result;
    };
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
