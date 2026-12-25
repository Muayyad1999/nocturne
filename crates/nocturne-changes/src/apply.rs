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
//! when the device reloads and what not to do until then.

use std::time::Duration;

use futures::StreamExt;
use futures::stream::FuturesUnordered;
use nocturne_app::connect::{self, Cli, CliOptions};
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::jobs::JobCtx;
use nocturne_app::util::now_ms;
use nocturne_app::{App, inventory};
use nocturne_drivers::hier::{self, Syntax};
use nocturne_drivers::profile::Platform;
use nocturne_drivers::session::DriverError;
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::compare;
use crate::db;
use crate::model::{
    Change, ChangeState, Check, GuardPlan, Options, Plan, Step, TargetResult, TargetState,
};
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
            let options = options.clone();
            let settings = settings.clone();
            in_flight.push(async move {
                let result = apply_device(
                    &app,
                    &ctx,
                    &change_id,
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
fn session_lost(err: &DriverError) -> bool {
    matches!(
        err,
        DriverError::Closed { .. } | DriverError::Channel(_) | DriverError::Timeout { .. }
    )
}

#[allow(clippy::too_many_lines, clippy::too_many_arguments)]
async fn apply_device(
    app: &App,
    ctx: &JobCtx,
    change_id: &str,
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
    let before = match cli.session().fetch_config(false).await {
        Ok(text) => text,
        Err(err) => {
            run.step("drift check", false, err.to_string());
            run.fail(TargetState::Failed, err.to_string());
            finish(&mut run, cli, settings).await;
            return run.result;
        }
    };
    run.hide.learn(&before);
    if sha256(&before) != plan.base_sha256 {
        let message = format!(
            "the configuration of `{}` changed since this was planned — plan again, look at what is different, and approve the new plan",
            device.name
        );
        run.step("drift check", false, message.clone());
        // Keep what the device looks like now: that is what the operator has to look at.
        if let Ok((version, _)) = app.store().config_insert(
            device_id,
            "running",
            &before,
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
        &before,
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

    // 5. Arm the dead-man switch before anything is sent.
    let mut armed: Option<Armed> = None;
    if let Some(guard) = &plan.guard {
        match arm(&mut cli, guard).await {
            Ok((detail, how)) => {
                armed = Some(how);
                run.step("arm guard", true, detail);
            }
            Err(message) => {
                run.step("arm guard", false, message.clone());
                run.fail(
                    TargetState::Failed,
                    format!(
                        "nothing was sent: the {} could not be armed ({message}), and this change needs one",
                        guard.name
                    ),
                );
                finish(&mut run, cli, settings).await;
                return run.result;
            }
        }
    }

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
            return lost(
                run,
                cli,
                app,
                &device.name,
                plan,
                &before,
                settings,
                syntax,
                armed.as_ref(),
                err,
            )
            .await;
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
        match cli.session().fetch_config(false).await {
            Ok(after) => {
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
                    run.result.after_version_id = store_after(app, device_id, &after, change_id);
                } else {
                    run.step("verify", false, bad.join(" | "));
                    failure = Some(bad.join(" | "));
                }
            }
            Err(err) if session_lost(&err) => {
                run.step("verify", false, err.to_string());
                return lost(
                    run,
                    cli,
                    app,
                    &device.name,
                    plan,
                    &before,
                    settings,
                    syntax,
                    armed.as_ref(),
                    err,
                )
                .await;
            }
            Err(err) => {
                run.step("verify", false, err.to_string());
                failure = Some(err.to_string());
            }
        }
    }

    // 8. Anything wrong: undo it.
    if let Some(message) = failure {
        let restored = roll_back(&mut run, &mut cli, plan, &before, syntax).await;
        match after_rollback(&mut run, &mut cli, plan, armed.as_ref(), restored).await {
            None => run.fail(TargetState::RolledBack, message),
            Some(words) => run.fail(
                TargetState::RollbackFailed,
                format!("{}. {words}", message.trim_end_matches('.')),
            ),
        }
        finish(&mut run, cli, settings).await;
        return run.result;
    }

    // 9. Disarm, then save — never the other way round.
    let disarmed = if armed.is_some() {
        disarm(&mut run, &mut cli, plan).await
    } else {
        true
    };
    if options.save {
        if !disarmed {
            run.step(
                "save",
                false,
                "not saved: the dead-man switch is still armed, and saving now would make the change survive the reload it will cause",
            );
        } else {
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

async fn arm(cli: &mut Cli, guard: &GuardPlan) -> Result<(String, Armed), String> {
    if guard.arm.is_empty() {
        return Err("the device type defines no command to arm it".into());
    }
    // With nothing to send, the disarm step would report the switch
    // cancelled and the change would be saved over a switch still armed.
    if guard.disarm.is_empty() {
        return Err(
            "the device type defines no command to cancel it, so it would fire after every change"
                .into(),
        );
    }
    let mut said = Vec::new();
    for command in &guard.arm {
        let output = cli
            .session()
            .exec(command)
            .await
            .map_err(|err| err.to_string())?;
        if let Some(error) = output.error {
            return Err(format!("`{command}`: {error}"));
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
fn clause(sentence: &str) -> String {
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
fn utc(ms: i64) -> String {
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

/// What becomes of the dead-man switch once a rollback has been tried, and
/// what a person is told: `None` when the device is back as it was (the
/// switch, if armed, is cancelled), else the words for the result.
///
/// A device the rollback could not put back keeps its switch: the reload
/// into the saved configuration is the one way back that is left, so it is
/// neither cancelled nor overtaken by a save. The words say what is left,
/// when the device reloads, and that the reload is to be cancelled only once
/// a person has put the configuration right.
async fn after_rollback(
    run: &mut Run<'_>,
    cli: &mut Cli,
    plan: &Plan,
    armed: Option<&Armed>,
    restored: Result<(), String>,
) -> Option<String> {
    let left = match restored {
        Ok(()) => {
            if armed.is_some() {
                disarm(run, cli, plan).await;
            }
            return None;
        }
        Err(left) => left,
    };
    let (Some(armed), Some(guard)) = (armed, plan.guard.as_ref()) else {
        return Some(format!(
            "The rollback failed: {left}. No dead-man switch was armed and nothing has been saved: `{}` stays like this until somebody puts it right.",
            run.device_name
        ));
    };
    let words = left_armed(&run.device_name, guard, armed);
    run.step("guard", true, format!("left armed: it {words}"));
    Some(format!(
        "The rollback failed: {left}. Its {} is left armed and {words}",
        guard.name
    ))
}

/// When a dead-man switch left armed fires, what it does, and what to do
/// until then — a clause that follows its name.
fn left_armed(device: &str, guard: &GuardPlan, armed: &Armed) -> String {
    let fires = armed
        .at
        .saturating_add(i64::from(guard.minutes).saturating_mul(60_000));
    let own_clock = quoted(&armed.said)
        .map(|said| format!(" (by its own clock, `{device}` answered: {said})"))
        .unwrap_or_default();
    let cancel = guard
        .disarm
        .iter()
        .map(|command| format!("`{command}`"))
        .collect::<Vec<_>>()
        .join(", then ");
    format!(
        "fires at about {} by Nocturne's clock, {} minutes after it was armed{own_clock}: {}. Nothing has been saved. Cancel it ({cancel}) only once the configuration has been put right by hand: until then it is the way back.",
        utc(fires),
        guard.minutes,
        clause(&guard.effect)
    )
}

/// Cancel the dead-man switch. Returns whether it is really disarmed.
async fn disarm(run: &mut Run<'_>, cli: &mut Cli, plan: &Plan) -> bool {
    let Some(guard) = &plan.guard else {
        return true;
    };
    for command in &guard.disarm {
        match cli.session().exec(command).await {
            Ok(output) => {
                if let Some(error) = output.error {
                    run.step(
                        "disarm guard",
                        false,
                        format!("`{command}`: {error} — {} is still armed", guard.name),
                    );
                    return false;
                }
            }
            Err(err) => {
                run.step(
                    "disarm guard",
                    false,
                    format!("{err} — {} is still armed", guard.name),
                );
                return false;
            }
        }
    }
    run.step("disarm guard", true, format!("{} cancelled", guard.name));
    true
}

/// Send the rollback and check that the device really is back where it was.
/// When it is not, what is left: the difference that remains, or why it
/// cannot be told.
async fn roll_back(
    run: &mut Run<'_>,
    cli: &mut Cli,
    plan: &Plan,
    before: &str,
    syntax: Syntax,
) -> Result<(), String> {
    let device = run.device_name.clone();
    let unknown = |err: &dyn std::fmt::Display| {
        format!(
            "what `{device}` holds now is not known: the session failed while it was being put back ({err})"
        )
    };
    if plan.rollback.is_empty() {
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
                return Err(unknown(&err));
            }
        }
    }

    // Did it actually come back?
    for attempt in 0..2 {
        let now = match cli.session().fetch_config(false).await {
            Ok(text) => text,
            Err(err) => {
                run.step(
                    "rollback",
                    false,
                    format!("the configuration could not be read back: {err}"),
                );
                return Err(format!(
                    "what `{device}` holds now is not known: its configuration could not be read back ({err})"
                ));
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
            return Err(format!(
                "`{device}` is still not what it was before the change — {remaining}"
            ));
        }
        // Second try: ask the engine for the difference from here.
        let second = hier::remediate(&now, before, syntax);
        if !second.supported || second.commands.is_empty() {
            let remaining = differences.describe(8, &run.hide);
            run.step(
                "rollback",
                false,
                format!(
                    "the device is not what it was before the change and no further commands could be derived — {remaining}"
                ),
            );
            return Err(format!(
                "`{device}` is not what it was before the change and no command could be worked out to put it back — {remaining}"
            ));
        }
        run.hide.learn_lines(&second.commands);
        run.step(
            "rollback",
            true,
            format!(
                "{} more commands derived from the device to finish undoing the change",
                second.commands.len()
            ),
        );
        match cli.session().configure(&second.commands).await {
            Ok(result) => run.sent(&result.lines),
            Err(err) => {
                run.step("rollback", false, err.to_string());
                return Err(unknown(&err));
            }
        }
    }
    Err(format!(
        "`{device}` is still not what it was before the change"
    ))
}

/// The session died in the middle of the change: reconnect and undo it, or
/// report what the device is about to do by itself.
#[allow(clippy::too_many_arguments)]
async fn lost(
    mut run: Run<'_>,
    mut cli: Cli,
    app: &App,
    device_name: &str,
    plan: &Plan,
    before: &str,
    settings: &Settings,
    syntax: Syntax,
    armed: Option<&Armed>,
    err: DriverError,
) -> TargetResult {
    // Let go of the session (and the device's lock) before trying again.
    take_transcript(&mut run, &mut cli, settings);
    drop(cli);
    let device_id = run.device_id.clone();
    let attempts = settings.reconnect_attempts.clamp(1, 10);
    let interval = Duration::from_secs(settings.reconnect_interval_s.clamp(1, 120) as u64);
    let mut reconnected = None;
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
                    format!("reached `{device_name}` again on attempt {attempt}"),
                );
                reconnected = Some(cli);
                break;
            }
            Err(error) => run.step(
                "reconnect",
                false,
                format!("attempt {attempt} of {attempts}: {}", error.message),
            ),
        }
    }

    let Some(mut cli) = reconnected else {
        if armed.is_some() {
            let guard = plan.guard.as_ref();
            let message = format!(
                "`{device_name}` could not be reached again after the session was lost ({err}). Its {} will fire in up to {} minutes: {}. Nothing has been saved, so the device comes back as it was.",
                guard
                    .map(|guard| guard.name.as_str())
                    .unwrap_or("dead-man switch"),
                guard.map(|guard| guard.minutes).unwrap_or_default(),
                guard
                    .map(|guard| guard.effect.as_str())
                    .unwrap_or("it undoes the change by itself"),
            );
            run.step("guard", true, message.clone());
            run.fail(TargetState::GuardFired, message);
        } else {
            let message = format!(
                "the session to `{device_name}` was lost while the change was being made ({err}), the device is unreachable and no dead-man switch was armed. Check it: its configuration may be half-changed."
            );
            run.fail(TargetState::Failed, message);
        }
        return run.result;
    };

    let restored = roll_back(&mut run, &mut cli, plan, before, syntax).await;
    match after_rollback(&mut run, &mut cli, plan, armed, restored).await {
        None => run.fail(
            TargetState::RolledBack,
            format!(
                "the session was lost while the change was being made ({err}); `{device_name}` was reached again and put back as it was"
            ),
        ),
        Some(words) => run.fail(
            TargetState::RollbackFailed,
            format!(
                "the session was lost while the change was being made ({err}); `{device_name}` was reached again and could not be put back completely. {words}"
            ),
        ),
    }
    finish(&mut run, cli, settings).await;
    run.result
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
