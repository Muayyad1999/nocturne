//! Read the devices again, and say who answered.
//!
//! `ipam.sync` works through what was collected before; pressing it twice
//! tells nothing new. This is the button a person means when they say "read
//! the devices": every device that can answer is asked for the tables the
//! address plan is made of, and only then are they worked through.
//!
//! What cannot be asked is not asked, and is listed with the reason. A list
//! of forty errors that say "this device type has no command for that" would
//! hide the one device that did not answer.

use std::collections::HashMap;

use nocturne_app::inventory::{self, DeviceFilter};
use nocturne_app::jobs::{self, JobCtx, JobFilter, JobSpec};
use nocturne_app::model::{DeviceRow, Transport};
use nocturne_app::{App, AppError, AppResult, collect, profiles};
use nocturne_drivers::collect::ProblemCode;
use nocturne_drivers::model::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::Settings;
use crate::sync::{self, SyncResult, Totals};
use crate::{collected, identity};

pub const JOB: &str = "ipam.reread";

/// The tables the address plan is made of, and the one that says which port a
/// holder is plugged into: where two devices have one address, that is where
/// somebody walks to next, and a port of last week is the wrong one.
const KINDS: [Kind; 4] = [Kind::Interfaces, Kind::Arp, Kind::Vlans, Kind::MacTable];

/// Devices read at a time, as many as any other collection reads.
const AT_A_TIME: usize = 4;

/// What came of reading the devices again.
#[derive(Debug, Default, Serialize)]
pub struct Reread {
    /// Devices that were asked: `answered` and `not_answered` together.
    pub asked: u32,
    pub answered: u32,
    /// Of those that answered, the ones with a table missing from the answer.
    pub partly: Vec<Outcome>,
    pub not_answered: Vec<Outcome>,
    /// Never asked, because there was nothing to ask or nobody to answer.
    pub not_asked: Vec<Outcome>,
    /// What the new tables changed.
    pub sync: Changed,
}

/// One device, and why it is on the list.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Outcome {
    pub device_id: String,
    pub device: String,
    pub reason: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Changed {
    pub prefixes_added: u32,
    pub addresses_updated: u32,
    pub addresses_changed_hands: u32,
    pub addresses_withdrawn: u32,
    pub addresses_aged_out: u32,
    pub conflicts: u32,
}

impl Changed {
    /// What `changed` since the devices were asked, whoever worked the tables
    /// through, and what the `last` sync has found there now.
    fn of(changed: Totals, last: &SyncResult) -> Changed {
        Changed {
            prefixes_added: changed.prefixes_added,
            addresses_updated: last.addresses_updated,
            addresses_changed_hands: changed.addresses_changed_hands,
            addresses_withdrawn: changed.addresses_withdrawn,
            addresses_aged_out: changed.addresses_aged_out,
            conflicts: u32::try_from(last.conflicts.len()).unwrap_or(u32::MAX),
        }
    }
}

/// A device to ask, and what for.
#[derive(Clone, Debug)]
struct Question {
    device_id: String,
    device: String,
    kinds: Vec<Kind>,
}

#[derive(Debug, Deserialize)]
struct ListedLab {
    id: String,
    #[serde(default)]
    running: bool,
}

/// Which labs are running, by id. Empty when nobody can say, and then their
/// devices are asked like any other and answer for themselves.
async fn labs_running(app: &App) -> HashMap<String, bool> {
    let Ok(answer) = app.rpc("labs.list", json!({})).await else {
        return HashMap::new();
    };
    serde_json::from_value::<Vec<ListedLab>>(answer)
        .unwrap_or_default()
        .into_iter()
        .map(|lab| (lab.id, lab.running))
        .collect()
}

/// What to ask a device for, or why not to ask it at all.
fn question(
    app: &App,
    row: &DeviceRow,
    running: &HashMap<String, bool>,
) -> Result<Vec<Kind>, String> {
    if row.device.transport == Transport::None {
        return Err("only watched, there is no way to log in".to_string());
    }
    if let Some(lab) = &row.device.lab
        && running.get(&lab.lab_id) == Some(&false)
    {
        return Err("the lab is stopped".to_string());
    }
    let device_type = collected::device_type(row);
    if device_type.is_empty() {
        // Logging in is what finds out what it is.
        return Ok(KINDS.to_vec());
    }
    let platform = profiles::platform(app, device_type).map_err(|err| err.message)?;
    let known = collect::supported_kinds(&platform);
    let kinds: Vec<Kind> = KINDS
        .into_iter()
        .filter(|kind| known.contains(kind))
        .collect();
    if !kinds.contains(&Kind::Interfaces) && !kinds.contains(&Kind::Arp) {
        return Err(format!(
            "the device type {} has no command for addresses",
            platform.profile.name
        ));
    }
    Ok(kinds)
}

/// Start reading. The devices are named, or all of them; asked a second time
/// while the first is still at it, the answer is the job that is running.
pub async fn start(app: &App, settings: Settings, wanted: &[String]) -> AppResult<Value> {
    let mut ids: Vec<String> = Vec::new();
    for reference in wanted {
        let device = inventory::find(app, reference)?;
        if !ids.contains(&device.id) {
            ids.push(device.id);
        }
    }
    let running = labs_running(app).await;
    let mut questions: Vec<Question> = Vec::new();
    let mut not_asked: Vec<Outcome> = Vec::new();
    for row in inventory::list(app, &DeviceFilter::default())? {
        if !ids.is_empty() && !ids.contains(&row.device.id) {
            continue;
        }
        let (device_id, device) = (row.device.id.clone(), row.device.name.clone());
        match question(app, &row, &running) {
            Ok(kinds) => questions.push(Question {
                device_id,
                device,
                kinds,
            }),
            Err(reason) => not_asked.push(Outcome {
                device_id,
                device,
                reason,
            }),
        }
    }
    if questions.is_empty() {
        return Err(match not_asked.first() {
            None => AppError::invalid("there is no device to read yet: add one, or build a lab"),
            Some(only) if not_asked.len() == 1 => {
                AppError::invalid(format!("{} cannot be read: {}", only.device, only.reason))
            }
            Some(_) => AppError::invalid(format!(
                "none of these {} devices can be read; {}: {}",
                not_asked.len(),
                not_asked[0].device,
                not_asked[0].reason
            )),
        }
        .with_details(json!({"not_asked": not_asked})));
    }

    let asked: Vec<String> = questions
        .iter()
        .map(|question| question.device_id.clone())
        .collect();
    let state = app.state::<sync::SyncState>();
    let _one_press_at_a_time = state
        .starting
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let at_it = jobs::list(
        app,
        &JobFilter {
            state: Some("running".into()),
            kind: Some(JOB.into()),
            ..JobFilter::default()
        },
    )?;
    if let Some(job) = at_it.iter().find(|job| job.device_ids == asked) {
        return Ok(jobs::started(job));
    }
    let title = match questions.as_slice() {
        [only] => format!("Read the addresses of {}", only.device),
        all => format!("Read the addresses of {} devices", all.len()),
    };
    let spec = JobSpec::new(JOB, title).devices(&asked);
    let before = sync::totals(app);
    let job = jobs::start(app, spec, move |ctx| {
        read(ctx, settings, questions, not_asked, before)
    });
    Ok(jobs::started(&job))
}

async fn read(
    ctx: JobCtx,
    settings: Settings,
    questions: Vec<Question>,
    not_asked: Vec<Outcome>,
    before: Totals,
) -> AppResult<Value> {
    for silent in &not_asked {
        ctx.device(
            &silent.device_id,
            "info",
            format!("{} was not asked: {}", silent.device, silent.reason),
        );
    }
    let asked = questions.clone();
    let answers = ctx
        .for_each(questions, AT_A_TIME, |ctx, question| async move {
            Ok(ask(&ctx, &question).await)
        })
        .await;
    // What was read before the job was stopped is read; it is in the tables
    // and the next sync finds it there.
    ctx.check()?;

    let mut result = Reread {
        asked: u32::try_from(asked.len()).unwrap_or(u32::MAX),
        not_asked,
        ..Reread::default()
    };
    for (question, answer) in asked.iter().zip(answers) {
        let outcome = |reason: String| Outcome {
            device_id: question.device_id.clone(),
            device: question.device.clone(),
            reason,
        };
        match answer? {
            Answer::Whole => result.answered += 1,
            Answer::Partly(reason) => {
                result.answered += 1;
                result.partly.push(outcome(reason));
            }
            Answer::Nothing(reason) => result.not_answered.push(outcome(reason)),
        }
    }

    ctx.status("Working through what they said");
    let app = ctx.app().clone();
    identity::forget_ports(&app);
    let synced = sync::sync(&app, &settings, &[])?;
    crate::api::tell_sync(&app, &synced);
    result.sync = Changed::of(sync::totals(&app).since(before), &synced);
    ctx.info(format!(
        "{} of {} devices answered{}",
        result.answered,
        result.asked,
        match result.not_answered.len() {
            0 => String::new(),
            _ => format!(
                "; not {}",
                result
                    .not_answered
                    .iter()
                    .map(|silent| silent.device.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    ));
    Ok(serde_json::to_value(result)?)
}

enum Answer {
    Whole,
    Partly(String),
    Nothing(String),
}

async fn ask(ctx: &JobCtx, question: &Question) -> Answer {
    ctx.status(format!("Reading {}", question.device));
    let mut kinds = question.kinds.clone();
    if inventory::state_of(ctx.app(), &question.device_id).is_ok_and(|state| state.facts.is_none())
    {
        // Its serial number tells a device that was entered twice from two
        // devices with one address. It never changes, so once is enough, and
        // no address is missing without it.
        kinds.push(Kind::Facts);
    }
    let snapshot = match collect::run(ctx.app(), &question.device_id, &kinds).await {
        Ok(snapshot) => snapshot,
        Err(err) => {
            ctx.device(
                &question.device_id,
                "error",
                format!("{} did not answer: {}", question.device, err.message),
            );
            return Answer::Nothing(err.message);
        }
    };
    // A table the device type turns out to have no command for is not a table
    // that is missing. Nor are the VLANs and the MAC table of a router, which
    // refuses the question every time: only a table that was there before can
    // be missing.
    let has_none = |kind: Kind| {
        matches!(kind, Kind::Vlans | Kind::MacTable)
            && matches!(
                collect::latest(ctx.app(), &question.device_id, kind),
                Ok(None)
            )
    };
    let (never_there, missing): (Vec<_>, Vec<_>) = snapshot
        .problems
        .iter()
        .filter(|problem| {
            question.kinds.contains(&problem.kind) && problem.code != ProblemCode::Unsupported
        })
        .partition(|problem| has_none(problem.kind));
    let told = |problems: Vec<&nocturne_drivers::collect::Problem>| {
        problems
            .iter()
            .map(|problem| format!("{}: {}", table_name(problem.kind), problem.message))
            .collect::<Vec<_>>()
    };
    let (never_there, missing) = (told(never_there), told(missing));
    let read_any = question.kinds.iter().any(|kind| snapshot.has(*kind));
    let level = if missing.is_empty() { "info" } else { "warn" };
    let reason = missing.join("; ");
    ctx.device(
        &question.device_id,
        level,
        if missing.is_empty() {
            // It may have failed for another reason, the first time it was
            // asked for: whoever wonders finds it here.
            match never_there.as_slice() {
                [] => format!("{} answered", question.device),
                without => format!(
                    "{} answered, without {}",
                    question.device,
                    without.join("; ")
                ),
            }
        } else {
            format!("{}: {reason}", question.device)
        },
    );
    match (missing.is_empty(), read_any) {
        (true, true) => Answer::Whole,
        (true, false) => Answer::Nothing("answered, and had none of the tables".to_string()),
        (false, true) => Answer::Partly(reason),
        (false, false) => Answer::Nothing(reason),
    }
}

/// How a sentence calls a table.
fn table_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Interfaces => "its interfaces",
        Kind::Arp => "its ARP table",
        Kind::Vlans => "its VLANs",
        Kind::MacTable => "its MAC table",
        _ => kind.as_str(),
    }
}
