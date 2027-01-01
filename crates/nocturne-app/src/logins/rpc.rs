//! What a person sees of the ledger, and what a person decides.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::address::Known;
use super::book::{Book, Key, List, Lock, Login, View, Why, Word};
use super::{
    By, Ledger, Offered, Reach, Visitor, Way, changed, from_vault, make_of, manual, typed,
};
use crate::app::{App, Router};
use crate::certificates::{self, Trusted};
use crate::error::{AppError, AppResult};
use crate::model::collections::{CREDENTIALS, DEVICES};
use crate::model::{Credential, Device};
use crate::stream::http::{Failed, first_reach};
use crate::stream::{Lane, maker, standard, video};
use crate::util::now_ms;
use crate::{inventory, logins};

/// One login at one device, as far as it is known here.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LoginState {
    pub device_id: String,
    /// `null`: somebody typed it for one try.
    pub credential_id: Option<String>,
    pub list: List,
    pub word: Word,
    /// When it was last heard, `null` when it was never tried.
    pub at: Option<i64>,
    pub worked_at: Option<i64>,
    /// Nothing signs in with it by itself until somebody says so.
    pub stopped: bool,
    /// Wrong and unanswered tries of ours that count at this device now,
    /// whatever login they were made with.
    pub tries: u32,
    /// `null`: nobody knows, because the device's own numbers were not read.
    pub tries_left: Option<u32>,
    /// How many it takes: its own number, or the one that is assumed.
    /// `null`: it locks nobody out.
    pub limit: Option<u32>,
    pub locked_until: Option<i64>,
    /// Whether the numbers were read from this device.
    pub lock_from: LockFrom,
    pub lock: Option<Lock>,
    /// What the maker's manual says. Shown, and never relied on.
    pub manual_tries: Option<u32>,
    pub manual_minutes: Option<u32>,
    /// A person can try it once more now.
    pub may_try: bool,
    /// When that can be done again. `null` beside `may_try: false`: when
    /// somebody unlocked it at the device.
    pub again_at: Option<i64>,
    /// A person allowed this device to be told the password itself.
    pub basic: bool,
    /// How the device was reached: over HTTPS or in clear, by the way in.
    pub reached: std::collections::BTreeMap<Way, Reach>,
    /// Who else signs in to it. `null`: its own list was not read.
    pub who_else: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LockFrom {
    Device,
    Assumed,
}

fn row(
    device: &Device,
    key: &Key,
    login: Option<&Login>,
    view: &View<'_>,
    known: &Known,
) -> LoginState {
    let refused = view.no_try_by_hand(key);
    LoginState {
        device_id: device.id.clone(),
        credential_id: key.credential_id.clone(),
        list: key.list,
        word: login.map_or(Word::NotTried, |login| login.word),
        at: login.map(|login| login.at),
        worked_at: login.and_then(|login| login.worked_at),
        stopped: login.is_some_and(|login| login.stopped),
        tries: view.ours(),
        tries_left: view.tries_left(),
        limit: view.limit(),
        locked_until: view.locked_until(),
        lock_from: if view.is_read() {
            LockFrom::Device
        } else {
            LockFrom::Assumed
        },
        lock: view.lock().cloned(),
        manual_tries: view.manual.tries,
        manual_minutes: view.manual.minutes,
        may_try: refused.is_none(),
        again_at: refused.and_then(|why| match why {
            Why::Locked { until } => Some(until),
            Why::Count { until, .. } => until,
            Why::Stopped { .. } => None,
        }),
        basic: known.basic.is_some(),
        reached: known.reached.clone(),
        who_else: None,
    }
}

/// What is known of the logins at these devices, or at all of them. A device
/// nobody signs in to like this has no row.
pub fn state(app: &App, device_ids: Option<&[String]>) -> AppResult<Vec<LoginState>> {
    let ledger = app.state::<Ledger>();
    let credentials: Vec<Credential> = app.store().list(CREDENTIALS)?;
    let version = |id: &str| {
        credentials
            .iter()
            .find(|credential| credential.id == id)
            .map(|credential| credential.login_version)
    };
    let now = ledger.now();
    let mut rows = Vec::new();
    let mut devices: Vec<Device> = app.store().list(DEVICES)?;
    devices.sort_by_key(|device| device.name.to_lowercase());
    for device in devices {
        if device_ids.is_some_and(|ids| !ids.contains(&device.id)) {
            continue;
        }
        let make = make_of(app, &device);
        ledger.view(&device, manual(make.as_deref()), now, |view| {
            let mut keys: Vec<Key> = Vec::new();
            for login in &view.own.logins {
                let mut key = login.key.clone();
                if let Some(id) = &key.credential_id {
                    // Of an entry that is gone nothing is left to say, and one
                    // with a new password is a login nobody tried.
                    let Some(version) = version(id) else { continue };
                    key.version = version;
                }
                keys.push(key);
            }
            if let (Some(_), Some(id)) = (&make, &device.credential_id)
                && let Some(version) = version(id)
                && !keys
                    .iter()
                    .any(|key| key.credential_id.as_ref() == Some(id) && key.list == List::Device)
            {
                keys.push(Key {
                    credential_id: Some(id.clone()),
                    version,
                    list: List::Device,
                });
            }
            for key in &keys {
                rows.push(row(&device, key, view.login(key), view, &view.own.known));
            }
        });
    }
    Ok(rows)
}

fn of_device(app: &App, device_id: &str) -> AppResult<Vec<LoginState>> {
    state(app, Some(&[device_id.to_string()]))
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct StateParams {
    device_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgetManyParams {
    device_id: Option<String>,
    /// Several at once: one password was changed on forty cameras.
    device_ids: Option<Vec<String>>,
    #[serde(default)]
    unlocked: bool,
}

/// [`forget`] for each of them. Whoever unlocked devices went to each, so that
/// is said of one at a time.
fn forget_many(app: &App, params: ForgetManyParams) -> AppResult<Vec<LoginState>> {
    let ids = match (params.device_id, params.device_ids) {
        (Some(device_id), None) => vec![device_id],
        (None, Some(ids)) if !params.unlocked => ids,
        _ => {
            return Err(AppError::invalid(
                "either one device, or several that were not unlocked",
            ));
        }
    };
    // All of them or none: half of a list is hard to go on from.
    for id in &ids {
        inventory::get(app, id)?;
    }
    let unlocked = params.unlocked;
    for device_id in &ids {
        let device_id = device_id.clone();
        forget(
            app,
            &ForgetParams {
                device_id,
                unlocked,
            },
        )?;
    }
    state(app, Some(&ids))
}

struct ForgetParams {
    device_id: String,
    /// Somebody unlocked it at the device itself.
    unlocked: bool,
}

/// Lets the program sign in by itself again. What the device counts it goes on
/// counting, so the count stays as well; only a person who was at the device
/// can say that it begins anew there.
fn forget(app: &App, params: &ForgetParams) -> AppResult<()> {
    let device = inventory::get(app, &params.device_id)?;
    let ledger = app.state::<Ledger>();
    let make = make_of(app, &device);
    let now = ledger.now();
    let (ids, ends_by_itself) = ledger.view(&device, manual(make.as_deref()), now, |view| {
        let mut ids: Vec<String> = view.copies.iter().map(|b| b.device_id.clone()).collect();
        ids.push(device.id.clone());
        (ids, !view.never_ends() && view.locked_until().is_none())
    });
    if params.unlocked && ends_by_itself {
        return Err(AppError::conflict(format!(
            "the tries at `{}` stop counting by themselves; nothing has to be unlocked",
            device.name
        )));
    }
    for id in ids {
        let lifted = ledger.write(&id, false, |book| {
            let lifted: Vec<(List, Word)> = book
                .logins
                .iter_mut()
                .filter(|login| login.stopped)
                .map(|login| {
                    login.stopped = false;
                    login.refusals = 0;
                    login.retried = false;
                    (login.key.list, login.word)
                })
                .collect();
            if params.unlocked {
                book.tries.retain(super::book::is_open);
                book.locked_until = None;
                book.told = None;
            }
            lifted
        })?;
        for (list, word) in lifted {
            changed(app, &id, list, word);
        }
    }
    if params.unlocked {
        ledger.unlocked_at(app, &device)?;
    }
    ledger.settled.notify_waiters();
    app.audit(
        "login.forget",
        Some(&device.id),
        if params.unlocked {
            format!(
                "`{}` was unlocked at the device; its logins are tried again",
                device.name
            )
        } else {
            format!(
                "The logins at `{}` are tried again from now on",
                device.name
            )
        },
        json!({"unlocked": params.unlocked}),
    );
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AllowParams {
    device_id: String,
    /// This one device may be told the password itself.
    basic: bool,
}

fn allow(app: &App, params: &AllowParams) -> AppResult<Vec<LoginState>> {
    let device = inventory::get(app, &params.device_id)?;
    app.state::<Ledger>().write(&device.id, false, |book| {
        book.known.basic = params.basic.then(now_ms);
    })?;
    app.audit(
        "login.allow",
        Some(&device.id),
        if params.basic {
            format!(
                "Allowed the password itself to be sent to `{}`",
                device.name
            )
        } else {
            format!(
                "The password itself is not sent to `{}` any more",
                device.name
            )
        },
        json!({"basic": params.basic}),
    );
    app.publish("logins.changed", &json!({"device_id": device.id}));
    of_device(app, &device.id)
}

/// Somebody tries a login, once.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TryParams {
    device_id: String,
    /// The one of the device where nothing else is said.
    credential_id: Option<String>,
    /// A login typed for this one try. It is kept nowhere.
    username: Option<String>,
    password: Option<String>,
    way: Option<Way>,
    /// Over HTTP, where whoever listens reads everything but the password.
    #[serde(default)]
    http: bool,
    port: Option<u16>,
    /// Of a stream.
    path: Option<String>,
    /// What is at this address now is this device.
    #[serde(default)]
    this_one: bool,
}

/// How a try ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Ended {
    Worked,
    Refused,
    /// The login is right, and this account may not do what was asked.
    NotAllowed,
    /// The device answered without asking who it is.
    NotAsked,
    /// It answered something else. The try counts until the login works.
    Unclear,
}

#[derive(Serialize)]
struct Tried {
    ended: Ended,
    /// The words for it, where there is more to say than the word.
    why: Option<String>,
    way: Way,
    reached: Reach,
    /// Of an encrypted connection: the certificate that is trusted from now
    /// on, to be compared with the one the device shows on its own page.
    certificate: Option<Trusted>,
    state: Vec<LoginState>,
}

fn way_of(make: Option<&nocturne_drivers::web::Make>) -> Option<Way> {
    let make = make?;
    if maker::first_question(make).is_some() {
        Some(Way::Web)
    } else if make
        .api
        .schemes
        .iter()
        .any(|scheme| scheme.starts_with("http"))
    {
        Some(Way::Onvif)
    } else {
        Some(Way::Rtsp)
    }
}

/// The main stream of the first camera, where the file of the make writes its
/// address down.
fn usual_path(make: Option<&nocturne_drivers::web::Make>) -> Option<String> {
    use nocturne_drivers::web::spec::StreamBy;
    make?.streams.get("main")?.iter().find_map(|way| {
        let StreamBy::Address(address) = &way.by else {
            return None;
        };
        let address = address.replace("{channel}", "1");
        (address.starts_with('/') && !address.contains('{')).then_some(address)
    })
}

async fn try_once(app: &App, params: TryParams) -> AppResult<Tried> {
    let device = inventory::get(app, &params.device_id)?;
    let make = make_of(app, &device);
    let way = params.way.or_else(|| way_of(make.as_deref())).ok_or_else(|| {
        AppError::invalid(format!(
            "`{}` is no camera and no recorder by its device type; say how to sign in: over the open standard or as a stream",
            device.name
        ))
    })?;
    let list = way.list(make.as_deref());
    let login: Offered = match (&params.username, &params.password, &params.credential_id) {
        (Some(username), Some(password), None) if !username.is_empty() => {
            typed(app, username, password, list)
        }
        (None, None, chosen) => {
            let id = chosen
                .as_deref()
                .or(device.credential_id.as_deref())
                .ok_or_else(|| {
                    AppError::invalid(format!(
                        "`{}` has no login; choose or type one",
                        device.name
                    ))
                })?;
            from_vault(app, id, list)?
        }
        _ => {
            return Err(AppError::invalid(
                "either a stored login, or a user name and a password",
            ));
        }
    };
    let visitor = Visitor {
        device: device.clone(),
        make: make.clone(),
        way,
        by: By::Hand,
        lane: if way == Way::Rtsp {
            Lane::Stream
        } else {
            Lane::Question
        },
        this_one: params.this_one,
    };
    let remembered = logins::recognise(app, &visitor)?.reach;
    let usual = first_reach(&visitor);
    let plain = |scheme: &str| {
        make.as_ref()
            .and_then(|make| make.api.ports.get(scheme).copied())
            .unwrap_or(80)
    };
    let reach = match (params.http && way != Way::Rtsp, params.port) {
        (true, port) => Reach {
            tls: false,
            port: port.unwrap_or_else(|| plain("http")),
        },
        (false, Some(port)) => Reach {
            tls: usual.tls,
            port,
        },
        (false, None) => remembered.unwrap_or(usual),
    };

    let credential_id = params.credential_id.or_else(|| {
        params
            .username
            .is_none()
            .then(|| device.credential_id.clone())
            .flatten()
    });
    let tell = |ended: Option<Ended>| {
        app.audit(
            "login.try",
            Some(&device.id),
            format!(
                "Tried a login at `{}` by hand: {}",
                device.name,
                match ended {
                    Some(Ended::Worked) => "it works",
                    Some(Ended::Refused) => "it was refused",
                    Some(Ended::NotAllowed) => "it may not do this",
                    Some(Ended::NotAsked) => "the device asked for none",
                    Some(Ended::Unclear) => "the answer does not say",
                    None => "there was no usable answer, and it counts",
                }
            ),
            json!({
                "credential_id": credential_id, "way": way, "ended": ended,
                "reached": reach, "this_one": params.this_one,
            }),
        );
    };
    let key = login.key.clone();
    let counted = || {
        let book = app.state::<Ledger>().book(&device.id);
        book.tries.iter().filter(|t| t.key == key).count()
    };
    let before = counted();
    let asked = ask(app, &visitor, make.as_ref(), login, reach, params.path).await;
    let (ended, why) = match asked {
        Ok(ended) => ended,
        Err(err) => {
            // It went out: who tried it must be found when the device locks.
            if counted() > before {
                tell(None);
            }
            return Err(over_http(&device, reach, err));
        }
    };
    tell(Some(ended));
    Ok(Tried {
        ended,
        why,
        way,
        reached: reach,
        certificate: reach
            .tls
            .then(|| certificates::known(app, &device.id, reach.port))
            .transpose()?
            .flatten(),
        state: of_device(app, &device.id)?,
    })
}

async fn ask(
    app: &App,
    visitor: &Visitor,
    make: Option<&std::sync::Arc<nocturne_drivers::web::Make>>,
    login: Offered,
    reach: Reach,
    path: Option<String>,
) -> AppResult<(Ended, Option<String>)> {
    let device = &visitor.device;
    let word = |login: &Offered| {
        let book: Book = app.state::<Ledger>().book(&device.id);
        book.login(&login.key).map(|login| login.word)
    };
    match visitor.way {
        Way::Web => {
            let (Some(make), Some(question)) =
                (make, make.and_then(|make| maker::first_question(make)))
            else {
                return Err(AppError::invalid(format!(
                    "the device type of `{}` has no questions in a maker's own words; try the open standard or the stream",
                    device.name
                )));
            };
            // What the device says itself of the tries that are left comes
            // before every assumption of ours.
            maker::tries_left(app, visitor, make, Some(reach)).await?;
            let name = question.name.clone();
            match maker::read(
                app,
                visitor,
                make,
                Some(login.clone()),
                &question,
                Some(reach),
            )
            .await
            {
                Ok(said) if !said.signed => Ok((Ended::NotAsked, None)),
                Ok(said) => {
                    use nocturne_drivers::web::Outcome;
                    Ok(match said.heard.outcome {
                        Outcome::Done | Outcome::Empty | Outcome::Absent => (Ended::Worked, None),
                        Outcome::NotAllowed if word(&login) == Some(Word::Worked) => {
                            (Ended::NotAllowed, said.heard.why)
                        }
                        Outcome::NotAllowed => (Ended::Refused, said.heard.why),
                        _ => (Ended::Unclear, Some(maker::explain(&name, &said.heard))),
                    })
                }
                Err(Failed::Refused { .. }) => {
                    maker::tries_left(app, visitor, make, Some(reach)).await?;
                    Ok((Ended::Refused, None))
                }
                Err(failed) => Err(failed.explain(visitor)),
            }
        }
        Way::Onvif => {
            let looked = standard::try_login(app, visitor, login.clone(), reach).await?;
            Ok(match word(&login) {
                _ if !looked => (Ended::NotAsked, None),
                Some(Word::Worked) => (Ended::Worked, None),
                Some(Word::NotTried) | None => (Ended::Unclear, None),
                Some(_) => (Ended::Refused, None),
            })
        }
        Way::Rtsp => {
            let path = path
                .or_else(|| usual_path(make.map(|make| &**make)))
                .unwrap_or_else(|| "/".to_string());
            match video::open(app, visitor, Some(&login), reach, &path).await {
                Ok((session, signed)) => {
                    session.close().await;
                    let ended = if signed {
                        Ended::Worked
                    } else {
                        Ended::NotAsked
                    };
                    Ok((ended, None))
                }
                Err(err) => match err.details.as_ref().map(|details| &details["reason"]) {
                    Some(Value::String(reason)) if reason == "login_refused" => {
                        Ok((Ended::Refused, None))
                    }
                    Some(Value::String(reason)) if reason == "not_allowed" => {
                        let ended = match word(&login) {
                            Some(Word::Worked) => Ended::NotAllowed,
                            _ => Ended::Refused,
                        };
                        Ok((ended, Some(err.message)))
                    }
                    // It was let in, and there is no such stream.
                    Some(Value::String(reason))
                        if matches!(reason.as_str(), "no_stream" | "full")
                            && word(&login) == Some(Word::Worked) =>
                    {
                        Ok((Ended::Worked, Some(err.message)))
                    }
                    _ => Err(err),
                },
            }
        }
    }
}

/// Nobody answered over HTTPS. That HTTP is asked instead is for a person to
/// say, also the first time: whoever stands between would only have to keep
/// the encrypted port silent.
fn over_http(device: &Device, reach: Reach, err: AppError) -> AppError {
    let nobody = matches!(
        err.code,
        "refused" | "unreachable" | "connect_timeout" | "timeout" | "tls" | "io" | "closed"
    );
    let reason = err.details.as_ref().map(|details| &details["reason"]);
    let too_old = reason.is_some_and(|reason| reason == "old_tls");
    if !reach.tls || !nobody || (err.details.is_some() && !too_old) {
        return err;
    }
    let why = if err.code == "tls" {
        err.message
    } else {
        format!(
            "`{}` does not answer over HTTPS on port {} ({})",
            device.name, reach.port, err.message
        )
    };
    // What HTTP means is said in both, before anybody presses the button.
    let instead = if too_old {
        "It can be asked over HTTP instead"
    } else {
        "If it only speaks HTTP, say so"
    };
    AppError::new(
        err.code,
        format!(
            "{why}. Nothing was sent. {instead}: the password stays hidden there, and everything else can be read on the way"
        ),
    )
    .with_details(json!({"reason": "no_https", "device_id": device.id, "port": reach.port}))
}

pub(super) fn register(router: &mut Router) {
    router.add("logins.state", |app: App, params: StateParams| async move {
        state(&app, params.device_ids.as_deref())
    });
    router.add(
        "logins.forget",
        |app: App, params: ForgetManyParams| async move { forget_many(&app, params) },
    );
    router.add("logins.allow", |app: App, params: AllowParams| async move {
        allow(&app, &params)
    });
    router.add("logins.try", |app: App, params: TryParams| async move {
        try_once(&app, params).await
    });
}
