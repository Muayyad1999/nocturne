//! `radio.links.refresh`: read the radios now and pair them again.
//!
//! The reading is the core's (`collect.run`), which opens the sessions, keeps
//! to the device type's read-only commands and stores what it read. This
//! only asks for it, waits, and keeps what did not work: a read that failed
//! is stored nowhere else.

use std::collections::BTreeSet;
use std::time::Duration;

use nocturne_app::jobs::{self, Job, JobCtx, JobSpec, JobState};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use nocturne_drivers::model::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::air::{Air, Failure};
use crate::calls;
use crate::state::RadioState;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct RefreshParams {
    /// Empty: every device whose radios can be read.
    device_ids: Vec<String>,
    /// Who asked: `user` (default), `schedule`, `assistant`.
    origin: Option<String>,
}

/// A device whose radios are not read because there is no way to, and why.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Skipped {
    device_id: String,
    name: String,
    why: &'static str,
}

/// The devices to ask, of all or of those a person named.
fn chosen(air: &Air, wanted: &[String]) -> AppResult<(Vec<String>, Vec<Skipped>)> {
    let mut asked = Vec::new();
    let mut skipped = Vec::new();
    if wanted.is_empty() {
        let readable = air
            .devices
            .values()
            .filter(|device| air.reads_radios(device) == Some(true));
        asked.extend(readable.map(|device| device.id.clone()));
        if asked.is_empty() {
            return Err(AppError::invalid(
                "no device of the inventory is of a type whose radios can be read",
            ));
        }
        return Ok((asked, skipped));
    }
    for reference in wanted {
        let device = air
            .find_device(reference)
            .ok_or_else(|| AppError::not_found(format!("device `{reference}`")))?;
        if asked.contains(&device.id)
            || skipped.iter().any(|it: &Skipped| it.device_id == device.id)
        {
            continue;
        }
        let why = match air.reads_radios(device) {
            Some(false) if !device.has_cli => "it has no command line to ask it on",
            Some(false) if device.profile.is_none() => "no device type here reads radios",
            Some(false) => "it is of a type whose radios are not read",
            // The type is found out when a session is opened.
            Some(true) | None => {
                asked.push(device.id.clone());
                continue;
            }
        };
        skipped.push(Skipped {
            device_id: device.id.clone(),
            name: device.name.clone(),
            why,
        });
    }
    if asked.is_empty() {
        let reasons: Vec<String> = skipped
            .iter()
            .map(|it| format!("{}: {}", it.name, it.why))
            .collect();
        return Err(AppError::invalid(format!(
            "none of these devices has radios that can be read ({})",
            reasons.join("; ")
        )));
    }
    Ok((asked, skipped))
}

pub async fn start(app: &App, params: RefreshParams) -> AppResult<Value> {
    let state = app.state::<RadioState>();
    let hub = state.current(app).await?;
    let (asked, skipped) = chosen(&hub.air, &params.device_ids)?;
    let title = match asked.as_slice() {
        [only] => {
            let name = hub.air.device(only).map(|device| device.name.as_str());
            format!("Read the radios of {}", name.unwrap_or(only))
        }
        several => format!("Read the radios of {} devices", several.len()),
    };
    drop(hub);
    let origin = params.origin.unwrap_or_else(|| "user".to_string());
    let spec = JobSpec::new("radio.refresh", title)
        .devices(&asked)
        .origin(&origin)
        .total(asked.len() as u64);
    let job = jobs::start(app, spec, move |ctx| async move {
        read_and_pair(&ctx, &asked, skipped, &origin).await
    });
    Ok(jobs::started(&job))
}

/// What this feature reads of the outcome of `collect.run`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Outcome {
    /// One for every device that was read or could not be. A reading that
    /// somebody stopped ends like any other and is silent about the rest.
    devices: Vec<OfDevice>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct OfDevice {
    device_id: String,
    name: String,
    problems: Vec<Problem>,
    error: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Problem {
    kind: String,
    /// `unsupported`, `failed`, or `partial`: rows were left out.
    code: String,
    message: String,
}

impl OfDevice {
    /// What went wrong in one way, in one sentence.
    fn said(&self, code: &str) -> Option<String> {
        let problems: Vec<String> = self
            .problems
            .iter()
            .filter(|problem| problem.code == code)
            .map(|problem| match problem.kind.as_str() {
                "radio" => format!("its radios: {}", problem.message),
                "radio_peers" => format!("what is registered on them: {}", problem.message),
                other => format!("{other}: {}", problem.message),
            })
            .collect();
        (!problems.is_empty()).then(|| problems.join("; "))
    }

    /// Its type, which may only have been found out by asking, has no read
    /// of the radios.
    fn reads_no_radios(&self) -> bool {
        let of = |problem: &Problem| problem.code == "unsupported" && problem.kind == "radio";
        self.problems.iter().any(of)
    }

    /// Why its radios could not be read, by an attempt that began at `at`.
    fn failure(&self, at: i64) -> Option<Failure> {
        // Without a session neither of the two was read, and there is nothing
        // to say of either. One that let us in says it of each read, also when
        // none worked: a read its type does not have is not one that failed.
        let no_session = self.error.clone().filter(|_| self.problems.is_empty());
        let failed = |kind: Kind| {
            let of = |problem: &Problem| problem.code == "failed" && problem.kind == kind.as_str();
            no_session.is_some() || self.problems.iter().any(of)
        };
        Some(Failure {
            at,
            message: no_session.clone().or_else(|| self.said("failed"))?,
            radios: failed(Kind::Radio),
            peers: failed(Kind::RadioPeers),
        })
    }
}

const STOPPED: &str = "the reading was stopped before it was done";

async fn read_and_pair(
    ctx: &JobCtx,
    asked: &[String],
    mut skipped: Vec<Skipped>,
    origin: &str,
) -> AppResult<Value> {
    let app = ctx.app();
    let state = app.state::<RadioState>();
    let before: BTreeSet<String> = {
        let hub = state.current(app).await?;
        hub.links().map(|(link, _)| link.id.clone()).collect()
    };
    let kinds = [Kind::Radio, Kind::RadioPeers];
    let began = now_ms();
    let reading = calls::collect(app, asked, &kinds, origin).await?;
    let read = follow(ctx, &reading).await?;
    // A reading that failed for every device, or was stopped, still says what
    // came of each one that was asked. Only one without a result broke down.
    if read.state != JobState::Succeeded && read.result.is_none() {
        let why = read.error.unwrap_or_else(|| match read.state {
            JobState::Cancelled => "it was cancelled".to_string(),
            _ => "it does not say why".to_string(),
        });
        return Err(AppError::unavailable(format!(
            "the radios were not read: {why}"
        )));
    }
    let outcome: Outcome = serde_json::from_value(read.result.unwrap_or_default())
        .map_err(|err| AppError::internal(format!("the outcome of the read is not one: {err}")))?;
    let told: BTreeSet<&String> = outcome.devices.iter().map(|it| &it.device_id).collect();
    if told.is_empty() {
        return Err(AppError::unavailable(format!(
            "the radios were not read: {STOPPED}"
        )));
    }

    let mut hub = state.current(app).await?;
    let (mut failed, mut incomplete) = (Vec::new(), Vec::new());
    for device in &outcome.devices {
        // Where one of the two reads worked the job did not fail for the
        // device. It fails as a whole when it did for every one of them.
        let level = if device.error.is_some() {
            "error"
        } else {
            "warn"
        };
        let entry = |why: &str| {
            ctx.device(&device.device_id, level, why);
            json!({"device_id": device.device_id, "name": device.name, "error": why})
        };
        if let Some(why) = device.said("partial") {
            incomplete.push(entry(&why));
        }
        if let Some(failure) = device.failure(began) {
            failed.push(entry(&failure.message));
            hub.failed(&device.device_id, failure);
        }
        if device.reads_no_radios() {
            let why = "it turned out to be of no type whose radios are read";
            ctx.skipped(&device.device_id, why);
            skipped.push(Skipped {
                device_id: device.device_id.clone(),
                name: device.name.clone(),
                why,
            });
        }
    }
    // These have not failed: nobody found out how they would have answered.
    for id in asked.iter().filter(|id| !told.contains(id)) {
        let name = hub.air.device(id).map(|device| device.name.as_str());
        let why = format!("it was not read: {STOPPED}");
        ctx.device(id, "error", &why);
        failed.push(json!({"device_id": id, "name": name.unwrap_or(id), "error": why}));
    }
    hub.look_again(app)?;
    let made: Vec<Value> = hub
        .links()
        .filter(|(link, _)| !before.contains(&link.id))
        .map(|(link, shown)| json!({"id": link.id, "name": shown.link.name}))
        .collect();
    Ok(json!({
        "asked": asked.len(),
        "failed": failed,
        "incomplete": incomplete,
        "skipped": skipped,
        "made": made,
        "links": hub.links().count(),
    }))
}

/// Wait for the reading to end, and pass on how far it is. When this job is
/// cancelled so is the reading: nobody else has asked for it.
async fn follow(ctx: &JobCtx, reading: &str) -> AppResult<Job> {
    let app = ctx.app();
    loop {
        let job = jobs::get(app, reading)?;
        ctx.progress(job.done, job.message.clone());
        if job.state.is_finished() {
            return Ok(job);
        }
        tokio::select! {
            _ = ctx.token().cancelled() => {
                jobs::cancel(app, reading)?;
                return Err(jobs::cancelled());
            }
            _ = tokio::time::sleep(Duration::from_millis(200)) => {}
        }
    }
}
