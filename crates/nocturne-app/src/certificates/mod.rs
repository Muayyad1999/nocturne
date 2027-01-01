//! The certificates of devices: which one each showed first, which were
//! refused since, and what somebody decides about one that was.
//!
//! A camera makes its own certificate, so no authority can vouch for it, and a
//! browser warns about every one of them. What can be known is whether it is
//! still the same. The first certificate at a device and port is remembered;
//! another one afterwards is either a device that was reset or exchanged, or
//! somebody in between who wants its password. Which of the two it is only a
//! person can say, and until then nothing is sent there: no login, no
//! question, and never the same over HTTP instead.
//!
//! It goes the way host keys go ([`crate::connect`]): a refused certificate
//! stays in `certificates.refused` until it is trusted or the device shows the
//! right one again, and it is not kept across a restart.

use std::collections::HashMap;

use chrono::DateTime;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use x509_parser::prelude::{FromDer, X509Certificate};

use crate::app::{App, AppBuilder, NoParams, Router};
use crate::error::{AppError, AppResult};
use crate::inventory;
use crate::model::Device;
use crate::store::Store;
use crate::util::now_ms;

#[cfg(test)]
mod tests;

const CERTIFICATES: &str = "certificates";
/// How long a certificate that turned up is remembered after the device showed
/// its own again. Two devices on one address answer in turns, and each turn
/// would otherwise be a new finding.
const REMEMBERED_FOR: i64 = 24 * 60 * 60_000;
/// The longest name out of a certificate that is kept: they are a stranger's
/// words.
const MAX_NAME: usize = 200;

/// What a device showed when a connection was made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub(crate) struct Presented {
    /// Of the whole certificate, as browsers show it.
    sha256: String,
    /// `null`: it could not be read out of it.
    subject: Option<String>,
    issuer: Option<String>,
    /// The last moment it is good for, in milliseconds.
    until: Option<i64>,
}

impl Presented {
    pub(crate) fn read(der: &[u8]) -> Presented {
        let sha256 = Sha256::digest(der)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":");
        let read = X509Certificate::from_der(der).ok().map(|(_, read)| read);
        let name = |name: &x509_parser::x509::X509Name<'_>| clean(&name.to_string());
        Presented {
            sha256,
            subject: read.as_ref().map(|read| name(read.subject())),
            issuer: read.as_ref().map(|read| name(read.issuer())),
            until: read
                .and_then(|read| DateTime::from_timestamp(read.validity().not_after.timestamp(), 0))
                .map(|until| until.timestamp_millis()),
        }
    }
}

fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect()
}

/// A certificate that is trusted for one device and port.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trusted {
    pub device_id: String,
    pub port: u16,
    pub sha256: String,
    pub subject: Option<String>,
    pub until: Option<i64>,
    pub first_seen: i64,
}

/// One that was refused, until somebody has decided about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Refused {
    device_id: String,
    port: u16,
    known: Trusted,
    presented: Presented,
    since: i64,
    at: i64,
}

/// What was refused, as the book of refused host keys keeps it.
#[derive(Default)]
pub(crate) struct Refusals(Mutex<Book>);

#[derive(Default)]
struct Book {
    waiting: HashMap<String, Refused>,
    /// Every refused certificate by place and fingerprint, first and last
    /// seen, so that the audit trail has one entry for it and not one a
    /// minute.
    met: HashMap<(String, String), (i64, i64)>,
}

impl Refusals {
    /// `true` when this one was not refused here before.
    fn note(&self, refused: Refused) -> bool {
        let id = id(&refused.device_id, refused.port);
        let now = refused.at;
        let mut book = self.0.lock();
        book.met.retain(|_, (_, last)| now - *last < REMEMBERED_FOR);
        let met = (id.clone(), refused.presented.sha256.clone());
        let first = book.met.get(&met).map(|(first, _)| *first);
        let since = first.unwrap_or(now);
        book.met.insert(met, (since, now));
        book.waiting.insert(id, Refused { since, ..refused });
        first.is_none()
    }

    fn settle(&self, id: &str) -> Option<Refused> {
        self.0.lock().waiting.remove(id)
    }

    /// Somebody decided: what is refused here afterwards is news.
    fn decided(&self, id: &str) {
        let mut book = self.0.lock();
        book.waiting.remove(id);
        book.met.retain(|(at, _), _| at != id);
    }
}

fn id(device_id: &str, port: u16) -> String {
    format!("{device_id}:{port}")
}

/// Is this the certificate of this device? The first one is remembered.
/// Called before a single byte of ours goes over the connection.
pub(crate) fn judge(app: &App, device: &Device, port: u16, presented: &Presented) -> AppResult<()> {
    let id = id(&device.id, port);
    let refusals = app.state::<Refusals>();
    let Some(known) = known(app, &device.id, port)? else {
        // Nobody can say of a port that is new whose it is, while somebody is
        // still to say whether this is the device at all.
        undecided(app, device, port)?;
        remember(app, &device.id, port, presented)?;
        changed(app, &device.id, port);
        return Ok(());
    };
    if known.sha256 == presented.sha256 {
        if refusals.settle(&id).is_some() {
            changed(app, &device.id, port);
        }
        return Ok(());
    }
    let now = now_ms();
    let details = json!({
        "reason": "certificate",
        "device_id": device.id,
        "port": port,
        "known": known,
        "presented": presented,
    });
    app.publish("connect.certificate_changed", &details);
    let first = refusals.note(Refused {
        device_id: device.id.clone(),
        port,
        known: known.clone(),
        presented: presented.clone(),
        since: now,
        at: now,
    });
    if first {
        app.audit(
            "connect.certificate_changed",
            Some(&device.id),
            format!(
                "Refused to talk to `{}` on port {port}: its certificate changed",
                device.name
            ),
            details.clone(),
        );
    }
    Err(AppError::new(
        "certificate",
        format!(
            "`{}` shows another certificate on port {port} than before (was {}, now {}). Nothing was sent. \
             If it was reset or exchanged, trust the new one under Settings → Security; if not, something may stand between Nocturne and the device.",
            device.name, short(&known.sha256), short(&presented.sha256)
        ),
    )
    .with_details(details))
}

/// Is somebody still to decide about this device? One that shows another
/// certificate at one port may be another device at every port, and the ways
/// in that have no certificate could not tell.
pub(crate) fn undecided(app: &App, device: &Device, port: u16) -> AppResult<()> {
    let refusals = app.state::<Refusals>();
    let book = refusals.0.lock();
    let Some(waiting) = book
        .waiting
        .values()
        .find(|refused| refused.device_id == device.id)
    else {
        return Ok(());
    };
    Err(AppError::new(
        "certificate",
        format!(
            "`{}` shows another certificate on port {} than before, so nothing was sent to its port {port} either. \
             If it was reset or exchanged, trust the new one under Settings → Security; if not, something may stand between Nocturne and the device.",
            device.name, waiting.port
        ),
    )
    .with_details(json!({
        "reason": "certificate",
        "device_id": device.id,
        "port": waiting.port,
        "known": waiting.known,
        "presented": waiting.presented,
    })))
}

/// Enough of a fingerprint for a sentence; the whole one is in the details.
fn short(sha256: &str) -> String {
    format!("{}…", sha256.get(..23).unwrap_or(sha256))
}

fn remember(app: &App, device_id: &str, port: u16, presented: &Presented) -> AppResult<()> {
    app.store().put(
        CERTIFICATES,
        &id(device_id, port),
        &Trusted {
            device_id: device_id.to_string(),
            port,
            sha256: presented.sha256.clone(),
            subject: presented.subject.clone(),
            until: presented.until,
            first_seen: now_ms(),
        },
    )
}

fn changed(app: &App, device_id: &str, port: u16) {
    app.publish(
        "certificates.changed",
        &json!({"device_id": device_id, "port": port}),
    );
}

/// The certificate that is trusted for a device and port.
pub(crate) fn known(app: &App, device_id: &str, port: u16) -> AppResult<Option<Trusted>> {
    app.store().get(CERTIFICATES, &id(device_id, port))
}

/// Whether the certificates say that two entries of the list, at one address,
/// are two devices: each is known by others, at other ports, as two cameras
/// are to which a router forwards a port each. At the same port another
/// certificate may be the next one of the same device.
pub(crate) fn of_two_devices(store: &Store, one: &str, other: &str) -> bool {
    let all: Vec<Trusted> = store.list(CERTIFICATES).unwrap_or_default();
    let of = |id: &str| -> Vec<&Trusted> { all.iter().filter(|c| c.device_id == id).collect() };
    let (one, other) = (of(one), of(other));
    let differ = |a: &Trusted, b: &Trusted| a.port != b.port && a.sha256 != b.sha256;
    !one.is_empty() && !other.is_empty() && one.iter().all(|a| other.iter().all(|b| differ(a, b)))
}

/// Everything of a device that is removed from the inventory.
pub(crate) fn forget_device(app: &App, device_id: &str) -> AppResult<()> {
    for known in trusted(app, Some(&[device_id.to_string()]))? {
        app.store()
            .delete(CERTIFICATES, &id(&known.device_id, known.port))?;
        if let Some(refusals) = app.maybe_state::<Refusals>() {
            refusals.decided(&id(&known.device_id, known.port));
        }
    }
    Ok(())
}

fn trusted(app: &App, device_ids: Option<&[String]>) -> AppResult<Vec<Trusted>> {
    let mut all: Vec<Trusted> = app.store().list(CERTIFICATES)?;
    all.retain(|one| device_ids.is_none_or(|ids| ids.contains(&one.device_id)));
    all.sort_by(|a, b| (&a.device_id, a.port).cmp(&(&b.device_id, b.port)));
    Ok(all)
}

// --------------------------------------------------------------------- RPC

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ListParams {
    device_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustParams {
    device_id: String,
    port: u16,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ForgetParams {
    device_id: String,
    port: Option<u16>,
}

/// Trusts exactly the certificate somebody looked at: the one that waits now
/// may have taken its place since.
fn trust(app: &App, params: &TrustParams) -> AppResult<Trusted> {
    let device = inventory::get(app, &params.device_id)?;
    let id = id(&device.id, params.port);
    let refusals = app.state::<Refusals>();
    let waiting = refusals.0.lock().waiting.get(&id).cloned();
    let Some(waiting) = waiting else {
        return Err(AppError::not_found(format!(
            "a refused certificate of `{}` on port {}",
            device.name, params.port
        )));
    };
    if waiting.presented.sha256 != params.sha256 {
        return Err(AppError::conflict(format!(
            "`{}` has shown yet another certificate since; look at that one first",
            device.name
        )));
    }
    remember(app, &device.id, params.port, &waiting.presented)?;
    refusals.decided(&id);
    app.audit(
        "certificate.trust",
        Some(&device.id),
        format!(
            "Trusted the new certificate of `{}` on port {}",
            device.name, params.port
        ),
        json!({"port": params.port, "known": waiting.known, "presented": waiting.presented}),
    );
    changed(app, &device.id, params.port);
    app.store().require(CERTIFICATES, &id, "certificate")
}

fn forget(app: &App, params: &ForgetParams) -> AppResult<usize> {
    let device = inventory::get(app, &params.device_id)?;
    let mut gone = trusted(app, Some(std::slice::from_ref(&device.id)))?;
    gone.retain(|known| params.port.is_none_or(|port| port == known.port));
    for known in &gone {
        let id = id(&device.id, known.port);
        app.store().delete(CERTIFICATES, &id)?;
        app.state::<Refusals>().decided(&id);
    }
    if !gone.is_empty() {
        app.audit(
            "certificate.forget",
            Some(&device.id),
            format!(
                "Forgot the certificate of `{}`: the next one it shows is taken",
                device.name
            ),
            json!({"forgotten": gone}),
        );
        for known in &gone {
            changed(app, &device.id, known.port);
        }
    }
    Ok(gone.len())
}

fn register(router: &mut Router) {
    router.add(
        "certificates.list",
        |app: App, params: ListParams| async move { trusted(&app, params.device_ids.as_deref()) },
    );
    router.add("certificates.refused", |app: App, _: NoParams| async move {
        let mut waiting: Vec<Refused> = app
            .state::<Refusals>()
            .0
            .lock()
            .waiting
            .values()
            .cloned()
            .collect();
        waiting.sort_by_key(|refused| std::cmp::Reverse(refused.at));
        Ok(waiting)
    });
    router.add(
        "certificates.trust",
        |app: App, params: TrustParams| async move { trust(&app, &params) },
    );
    router.add(
        "certificates.forget",
        |app: App, params: ForgetParams| async move {
            Ok::<Value, AppError>(json!({"forgotten": forget(&app, &params)?}))
        },
    );
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Refusals::default());
    register(&mut builder.router);
}
